//! OPAQUE login (RFC 9807) with Argon2id as the key-stretching function.
//!
//! Client steps return and accept plain bytes, so a host can carry the state
//! across a network round trip or hand the expensive finish step to a worker.

use crate::Error;
use argon2::{Algorithm, Argon2, Params, Version};
use generic_array::{ArrayLength, GenericArray};
use opaque_ke::errors::{InternalError, ProtocolError};
use opaque_ke::ksf::Ksf;
use opaque_ke::{
    CipherSuite, ClientLogin, ClientLoginFinishParameters, ClientRegistration,
    ClientRegistrationFinishParameters, CredentialFinalization, CredentialRequest,
    CredentialResponse, RegistrationRequest, RegistrationResponse, RegistrationUpload,
    Ristretto255, ServerLogin, ServerLoginParameters, ServerRegistration, ServerSetup, TripleDh,
};
use rand_core::OsRng;

/// Argon2id memory in KiB. Chosen in stage 0
/// (.agents/docs/decisions/login-cost.md).
pub const ARGON2_M_KIB: u32 = 128 * 1024;
/// Argon2id passes.
pub const ARGON2_T: u32 = 3;
/// Argon2id lanes. WASM has one thread, so more lanes would only cost time.
pub const ARGON2_P: u32 = 1;

pub struct Suite;

impl CipherSuite for Suite {
    type OprfCs = Ristretto255;
    type KeyExchange = TripleDh<Ristretto255, sha2::Sha512>;
    type Ksf = BikoKsf;
}

/// Argon2id with bikō's fixed parameters and a zero salt: the input is already
/// a per-user OPRF output, so the salt adds nothing.
#[derive(Default)]
pub struct BikoKsf;

impl Ksf for BikoKsf {
    fn hash<L: ArrayLength<u8>>(
        &self,
        input: GenericArray<u8, L>,
    ) -> Result<GenericArray<u8, L>, InternalError> {
        let params = Params::new(ARGON2_M_KIB, ARGON2_T, ARGON2_P, Some(L::USIZE))
            .map_err(|_| InternalError::KsfError)?;
        let mut out = GenericArray::default();
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(&input, &[0; 16], &mut out)
            .map_err(|_| InternalError::KsfError)?;
        Ok(out)
    }
}

fn proto(e: ProtocolError) -> Error {
    match e {
        ProtocolError::InvalidLoginError => Error::WrongPassword,
        ProtocolError::SerializationError => Error::Malformed,
        _ => Error::Crypto,
    }
}

/// The identifier OPAQUE binds a record to: the username, lowercased.
pub fn credential_identifier(username: &str) -> Vec<u8> {
    username.to_ascii_lowercase().into_bytes()
}

// ---------------------------------------------------------------- client

#[derive(Clone, Debug)]
pub struct Started {
    /// Send to the server.
    pub request: Vec<u8>,
    /// Keep for the finish step.
    pub state: Vec<u8>,
}

#[derive(Clone)]
pub struct RegistrationFinished {
    pub upload: Vec<u8>,
    pub export_key: Vec<u8>,
}

#[derive(Clone)]
pub struct LoginFinished {
    pub finalization: Vec<u8>,
    pub export_key: Vec<u8>,
}

pub fn registration_start(password: &[u8]) -> Result<Started, Error> {
    let r = ClientRegistration::<Suite>::start(&mut OsRng, password).map_err(proto)?;
    Ok(Started { request: r.message.serialize().to_vec(), state: r.state.serialize().to_vec() })
}

/// Runs Argon2id: keep it off the UI thread.
pub fn registration_finish(
    state: &[u8],
    password: &[u8],
    response: &[u8],
) -> Result<RegistrationFinished, Error> {
    let state = ClientRegistration::<Suite>::deserialize(state).map_err(proto)?;
    let response = RegistrationResponse::<Suite>::deserialize(response).map_err(proto)?;
    let r = state
        .finish(&mut OsRng, password, response, ClientRegistrationFinishParameters::default())
        .map_err(proto)?;
    Ok(RegistrationFinished {
        upload: r.message.serialize().to_vec(),
        export_key: r.export_key.to_vec(),
    })
}

pub fn login_start(password: &[u8]) -> Result<Started, Error> {
    let r = ClientLogin::<Suite>::start(&mut OsRng, password).map_err(proto)?;
    Ok(Started { request: r.message.serialize().to_vec(), state: r.state.serialize().to_vec() })
}

/// Runs Argon2id: keep it off the UI thread. Fails with `WrongPassword` when the
/// password is wrong or the username unknown (the two look the same).
pub fn login_finish(
    state: &[u8],
    password: &[u8],
    response: &[u8],
) -> Result<LoginFinished, Error> {
    let state = ClientLogin::<Suite>::deserialize(state).map_err(proto)?;
    let response = CredentialResponse::<Suite>::deserialize(response).map_err(proto)?;
    let r = state
        .finish(&mut OsRng, password, response, ClientLoginFinishParameters::default())
        .map_err(proto)?;
    Ok(LoginFinished {
        finalization: r.message.serialize().to_vec(),
        export_key: r.export_key.to_vec(),
    })
}

// ---------------------------------------------------------------- server

/// The server's long-term OPAQUE secrets (OPRF seed and key pair).
pub struct Server {
    setup: ServerSetup<Suite>,
}

impl Server {
    pub fn generate() -> Server {
        Server { setup: ServerSetup::<Suite>::new(&mut OsRng) }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.setup.serialize().to_vec()
    }

    pub fn from_bytes(b: &[u8]) -> Result<Server, Error> {
        Ok(Server { setup: ServerSetup::<Suite>::deserialize(b).map_err(|_| Error::Malformed)? })
    }

    pub fn registration_start(&self, request: &[u8], identifier: &[u8]) -> Result<Vec<u8>, Error> {
        let request = RegistrationRequest::<Suite>::deserialize(request).map_err(proto)?;
        let r =
            ServerRegistration::<Suite>::start(&self.setup, request, identifier).map_err(proto)?;
        Ok(r.message.serialize().to_vec())
    }

    /// Turns the client's upload into the record to store.
    pub fn registration_finish(upload: &[u8]) -> Result<Vec<u8>, Error> {
        let upload = RegistrationUpload::<Suite>::deserialize(upload).map_err(proto)?;
        Ok(ServerRegistration::<Suite>::finish(upload).serialize().to_vec())
    }

    /// With `record: None` this returns a fake response that looks the same as
    /// a real one and is stable per identifier.
    pub fn login_start(
        &self,
        record: Option<&[u8]>,
        request: &[u8],
        identifier: &[u8],
    ) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let record =
            record.map(ServerRegistration::<Suite>::deserialize).transpose().map_err(proto)?;
        let request = CredentialRequest::<Suite>::deserialize(request).map_err(proto)?;
        let r = ServerLogin::start(
            &mut OsRng,
            &self.setup,
            record,
            request,
            identifier,
            ServerLoginParameters::default(),
        )
        .map_err(proto)?;
        Ok((r.message.serialize().to_vec(), r.state.serialize().to_vec()))
    }

    /// Succeeds only if the client proved knowledge of the password.
    pub fn login_finish(state: &[u8], finalization: &[u8]) -> Result<(), Error> {
        let state = ServerLogin::<Suite>::deserialize(state).map_err(proto)?;
        let fin = CredentialFinalization::<Suite>::deserialize(finalization).map_err(proto)?;
        state.finish(fin, ServerLoginParameters::default()).map_err(proto)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_then_login() {
        let server = Server::generate();
        let server = Server::from_bytes(&server.to_bytes()).unwrap();
        let id = credential_identifier("Alice");

        let reg = registration_start(b"correct horse").unwrap();
        let resp = server.registration_start(&reg.request, &id).unwrap();
        let fin = registration_finish(&reg.state, b"correct horse", &resp).unwrap();
        let record = Server::registration_finish(&fin.upload).unwrap();
        assert_eq!(fin.export_key.len(), 64);

        // Right password: same export key, server accepts.
        let login = login_start(b"correct horse").unwrap();
        let (resp, sstate) = server.login_start(Some(&record), &login.request, &id).unwrap();
        let lf = login_finish(&login.state, b"correct horse", &resp).unwrap();
        assert_eq!(lf.export_key, fin.export_key);
        Server::login_finish(&sstate, &lf.finalization).unwrap();

        // Wrong password fails on the client.
        let login = login_start(b"wrong").unwrap();
        let (resp, _) = server.login_start(Some(&record), &login.request, &id).unwrap();
        assert!(matches!(login_finish(&login.state, b"wrong", &resp), Err(Error::WrongPassword)));

        // Unknown user: a fake response of the same size, which fails the same way.
        let login = login_start(b"anything").unwrap();
        let (fake, _) =
            server.login_start(None, &login.request, &credential_identifier("nobody")).unwrap();
        let (real, _) = server.login_start(Some(&record), &login.request, &id).unwrap();
        assert_eq!(fake.len(), real.len());
        assert!(matches!(
            login_finish(&login.state, b"anything", &fake),
            Err(Error::WrongPassword)
        ));
    }
}
