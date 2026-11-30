import { useAtomValue } from "jotai";
import { Redirect, Route, Switch } from "wouter";
import { Elsewhere, SignIn, SignUp, Splash } from "./screens/Auth";
import { authAtom } from "./state/atoms";
import { Toast } from "./ui/primitives";
import { Shell } from "./ui/Shell";

export function App({ takeOver }: { takeOver: () => void }) {
  const auth = useAtomValue(authAtom);
  let body: React.ReactNode;
  if (auth.phase === "starting") body = <Splash />;
  else if (auth.phase === "elsewhere") body = <Elsewhere onTakeOver={takeOver} />;
  else if (auth.phase === "unlocked") {
    body = (
      <Switch>
        <Route path="/signin">
          <Redirect to="/" replace />
        </Route>
        <Route path="/signup">
          <Redirect to="/" replace />
        </Route>
        <Route>
          <Shell />
        </Route>
      </Switch>
    );
  } else {
    body = (
      <Switch>
        <Route path="/signup">
          <SignUp />
        </Route>
        <Route>
          <SignIn />
        </Route>
      </Switch>
    );
  }
  return (
    <>
      {body}
      {/* Inside the window, the status bar carries these lines. */}
      {auth.phase !== "unlocked" && <Toast />}
    </>
  );
}
