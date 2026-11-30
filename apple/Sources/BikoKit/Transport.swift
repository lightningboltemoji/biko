// Where the engine's requests and socket go (decisions/embedded.md): a server
// over the network, or biko-server inside this app, reached without a socket.
// The engine can't tell them apart: the same paths, the same postcard frames.

import BikoCore
import Foundation

/// Where an account's notes live.
public enum NotesLocation: String, Sendable {
    case server
    /// biko-server inside the app, its data folder in Application Support.
    /// The raw value marks the kept session and the Secret Keys too.
    case thisMac = "this-mac"
}

/// Something that happened on the socket, delivered in order on the main actor.
enum SocketEvent {
    case frame(Data)
    /// It closed: the server's close code, if it sent one. Nothing follows.
    case closed(UInt16?)
}

@MainActor
protocol Transport: AnyObject {
    /// One request; nil when no answer came back (the engine's `httpFailed`).
    /// Answers may arrive in any order; the engine expects that.
    func request(method: String, path: String, token: String?, json: String?, bytes: Data?) async -> (status: UInt16, body: Data)?
    /// Opens the socket, replacing any open one; false if it can't be. Its
    /// frames, then its close, arrive through `onEvent`, in order.
    func openSocket(_ onEvent: @escaping @MainActor (SocketEvent) -> Void) -> Bool
    func send(_ frame: Data)
    func closeSocket()
}

// ---------------------------------------------------------------- network

/// A server over the network: URLSession and its WebSocket task.
@MainActor
final class NetworkTransport: Transport {
    private let session: URLSession
    private let base: @MainActor () -> URL?
    private var socket: URLSessionWebSocketTask?

    init(base: @escaping @MainActor () -> URL?) {
        let cfg = URLSessionConfiguration.default
        cfg.timeoutIntervalForRequest = 30
        cfg.waitsForConnectivity = false
        session = URLSession(configuration: cfg)
        self.base = base
    }

    func request(method: String, path: String, token: String?, json: String?, bytes: Data?) async -> (status: UInt16, body: Data)? {
        guard let url = base().flatMap({ URL(string: $0.absoluteString + path) }) else { return nil }
        var req = URLRequest(url: url)
        req.httpMethod = method
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let json {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = Data(json.utf8)
        } else if let bytes {
            req.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            req.httpBody = bytes
        }
        guard let (data, resp) = try? await session.data(for: req) else { return nil }
        return (UInt16((resp as? HTTPURLResponse)?.statusCode ?? 0), data)
    }

    func openSocket(_ onEvent: @escaping @MainActor (SocketEvent) -> Void) -> Bool {
        closeSocket()
        guard let base = base(), var comps = URLComponents(url: base, resolvingAgainstBaseURL: false) else { return false }
        comps.scheme = comps.scheme == "https" ? "wss" : "ws"
        comps.path += "/v1/ws"
        guard let url = comps.url else { return false }
        let task = session.webSocketTask(with: url)
        socket = task
        task.resume()
        // Frames sent now wait for the handshake; a failed one ends the receive loop.
        receive(task, onEvent)
        return true
    }

    /// The next frame is asked for only once the last is handled, so they stay in order.
    private func receive(_ task: URLSessionWebSocketTask, _ onEvent: @escaping @MainActor (SocketEvent) -> Void) {
        task.receive { [weak self] result in
            Task { @MainActor in
                guard let self, self.socket === task else { return }
                switch result {
                case .success(.data(let d)):
                    onEvent(.frame(d))
                    self.receive(task, onEvent)
                case .success:
                    self.receive(task, onEvent)
                case .failure:
                    self.socket = nil
                    onEvent(.closed(task.closeCode == .invalid ? nil : UInt16(task.closeCode.rawValue)))
                }
            }
        }
    }

    func send(_ frame: Data) {
        socket?.send(.data(frame)) { _ in }
    }

    func closeSocket() {
        socket?.cancel(with: .normalClosure, reason: nil)
        socket = nil
    }
}

// ---------------------------------------------------------------- this Mac

/// biko-server inside this app: requests go straight to its router, and the
/// socket is a pair of in-memory channels into its hub.
@MainActor
final class EmbeddedTransport: Transport {
    let server: LocalServer
    private var socket: LocalSocket?

    init(server: LocalServer) {
        self.server = server
    }

    func request(method: String, path: String, token: String?, json: String?, bytes: Data?) async -> (status: UInt16, body: Data)? {
        guard let a = try? await server.request(method: method, path: path, token: token, json: json, bytes: bytes) else { return nil }
        return (a.status, a.body)
    }

    func openSocket(_ onEvent: @escaping @MainActor (SocketEvent) -> Void) -> Bool {
        closeSocket()
        socket = try? server.connect(listener: OrderedListener(onEvent))
        return socket != nil
    }

    func send(_ frame: Data) {
        socket?.send(frame: frame)
    }

    func closeSocket() {
        socket?.close()
        socket = nil
    }
}

/// The server calls from its own threads, one call at a time and in order.
/// Each hops onto the main queue, a FIFO, so the engine sees frames in the
/// order they were sent; a `Task` per frame wouldn't promise that.
private final class OrderedListener: SocketListener, @unchecked Sendable {
    private let onEvent: @MainActor (SocketEvent) -> Void

    init(_ onEvent: @escaping @MainActor (SocketEvent) -> Void) {
        self.onEvent = onEvent
    }

    func frame(bytes: Data) { deliver(.frame(bytes)) }

    func closed(code: UInt16?) { deliver(.closed(code)) }

    private func deliver(_ event: SocketEvent) {
        let onEvent = self.onEvent
        DispatchQueue.main.async { MainActor.assumeIsolated { onEvent(event) } }
    }
}

/// An error from the core, readable: UniFFI's own description names the type.
public struct CoreError: LocalizedError {
    public let errorDescription: String?

    init(_ error: Error) {
        if case FfiError.Failed(let message) = error {
            errorDescription = message
        } else {
            errorDescription = error.localizedDescription
        }
    }
}
