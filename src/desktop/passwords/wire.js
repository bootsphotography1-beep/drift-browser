// Instantiated in a closure at document start. Only public keys, nonces
// and authenticated ciphertext cross the form IPC and ExecuteScript boundary.
// Synchronous delivery is required before submit can destroy the document.
function formWire(nacl, host) {
  const b64 = btoa.bind(window), raw = atob.bind(window);
  const bytes = s => Uint8Array.from(raw(s), c => c.charCodeAt(0));
  const pack = a => b64(String.fromCharCode(...a));
  const encoder = new TextEncoder(), decoder = new TextDecoder("utf-8", { fatal: true });
  const encode = encoder.encode.bind(encoder), decode = decoder.decode.bind(decoder);
  const parse = JSON.parse;
  const random = crypto.getRandomValues.bind(crypto);
  let shared, pub;
  function clear() {
    shared?.fill(0);
    shared = pub = null;
  }
  addEventListener("pagehide", clear);
  return {
    seal(text) {
      if (!shared) {
        const pair = nacl.box.keyPair();
        shared = nacl.box.before(bytes(host), pair.secretKey);
        pair.secretKey.fill(0);
        pub = pack(pair.publicKey);
      }
      const plain = encode(text), nonce = random(new Uint8Array(24));
      nonce[0] = 0;
      try {
        if (plain.length > 36864) throw new RangeError("Form too large");
        return pub + ":" + pack(nonce) + ":" + pack(nacl.box.after(plain, nonce, shared));
      } finally { plain.fill(0); }
    },
    receiver(fill, pay, look, site, key) {
      const deliver = (iv, body) => {
        if (!shared || window !== top || location.origin !== site) return false;
        let plain;
        try {
          const nonce = bytes(iv);
          if (nonce[0] !== 1) return false;
          plain = nacl.box.open.after(bytes(body), nonce, shared);
          if (!plain) return false;
          const [origin, doc, kind, args] = parse(decode(plain));
          if (origin !== site || doc !== key) return false;
          return kind === "login" ? fill(...args) : kind === "card" && pay(...args);
        } catch { return false; }
        finally { plain?.fill(0); }
      };
      Object.defineProperty(deliver, "look", { value: look });
      return deliver;
    }
  };
}
