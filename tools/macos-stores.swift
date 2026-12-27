// Run with tools/macos-stores.sh on macOS 14+.
import AppKit
import WebKit

let app = NSApplication.shared
let args = CommandLine.arguments
let writing = args[1] == "write"
let ids = args.dropFirst(2).map { UUID(uuidString: $0)! }
precondition(ids.count == 2 && ids[0] != ids[1])
let stores = ids.map { WKWebsiteDataStore(forIdentifier: $0) }
let group = DispatchGroup()
for (i, store) in stores.enumerated() {
    precondition(store.isPersistent && store.identifier == ids[i])
    let value = "account-\(i)"
    group.enter()
    if writing {
        let cookie = HTTPCookie(properties: [
            .name: "login", .value: value, .domain: "floe.invalid",
            .path: "/", .expires: Date().addingTimeInterval(3600)
        ])!
        store.httpCookieStore.setCookie(cookie) { group.leave() }
    } else {
        store.httpCookieStore.getAllCookies { cookies in
            precondition(cookies.filter { $0.name == "login" }.map(\.value) == [value])
            store.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) { group.leave() }
        }
    }
}
group.notify(queue: .main) {
    if writing {
        // Allow WebKit's network process to flush persistent cookies.
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { exit(0) }
    } else {
        print("PASS two persistent WebKit stores, distinct same-origin cookies after restart")
        exit(0)
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 25) { fatalError("WebKit timeout") }
app.run()
