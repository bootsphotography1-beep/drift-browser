import WebKit

let args = CommandLine.arguments
let store = WKContentRuleListStore(url: URL(fileURLWithPath: args[1], isDirectory: true))!
var paths = args.dropFirst(2)
func compileNext() {
    guard let path = paths.popFirst() else { exit(0) }
    let rules = try! String(contentsOfFile: path, encoding: .utf8)
    let name = URL(fileURLWithPath: path).lastPathComponent
    store.compileContentRuleList(forIdentifier: name, encodedContentRuleList: rules) { list, error in
        guard list != nil, error == nil else {
            print("WebKit rejected \(name) rules: \(String(describing: error))")
            exit(1)
        }
        print("WebKit compiled \(name) rules")
        compileNext()
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 45) { exit(2) }
compileNext()
RunLoop.main.run()
