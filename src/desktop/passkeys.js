// Runs before every page on macOS while floe may not use passkeys. See
// passkeys() in macos.rs. A page finds what an engine without them would show.
(() => {
  for (const name of [
    "PublicKeyCredential",
    "AuthenticatorResponse",
    "AuthenticatorAssertionResponse",
    "AuthenticatorAttestationResponse",
  ]) delete window[name];
  const proto = window.CredentialsContainer?.prototype;
  if (!proto) return;
  const { get, create } = proto;
  const ask = (method, self, args) => args[0]?.publicKey
    ? Promise.reject(new DOMException("Passkeys are not available in this browser.", "NotSupportedError"))
    : method.apply(self, args);
  const own = {
    get(options) { return ask(get, this, arguments); },
    create(options) { return ask(create, this, arguments); },
  };
  for (const name of ["get", "create"])
    Object.defineProperty(proto, name, { value: own[name], writable: true, enumerable: true, configurable: true });
})();
