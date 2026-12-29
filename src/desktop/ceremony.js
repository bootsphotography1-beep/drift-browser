// macOS only, and only in builds that cannot use passkeys. It notes that a page
// began a WebAuthn ceremony, so the shell can offer Safari. WebKit gets the same
// call and the page the same promise. Nothing in the request is sent anywhere:
// the shell hears one fixed word, and takes the address from the view itself.
(() => {
  const proto = window.CredentialsContainer?.prototype,
    port = window.webkit?.messageHandlers?.ipc;
  if (!proto || !port) return;
  const tell = port.postMessage.bind(port, '"passkey"'),
    call = Reflect.apply;
  for (const name of ["get", "create"]) {
    if (typeof proto[name] !== "function") continue;
    proto[name] = new Proxy(proto[name], {
      apply(native, self, args) {
        const answer = call(native, self, args);
        try {
          // A field that offers passkeys by itself asks on every visit, and nobody has chosen one yet.
          if (args[0]?.publicKey && args[0].mediation !== "conditional") tell();
        } catch {} // whatever the page passes, only WebKit judges it
        return answer;
      },
    });
  }
})();
