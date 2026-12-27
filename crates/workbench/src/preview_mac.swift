import Cocoa
import WebKit
@MainActor
class BrowserActions: NSObject {
    let view: WKWebView
    init(_ view: WKWebView) { self.view = view; super.init() }
    @objc func refresh(_ sender: Any?) { view.reload() }
    @objc func back(_ sender: Any?) { view.goBack() }
    @objc func forward(_ sender: Any?) { view.goForward() }
}
let env = ProcessInfo.processInfo.environment
guard let width = Double(env["SIGIL_PREVIEW_WIDTH"] ?? ""),
      let height = Double(env["SIGIL_PREVIEW_HEIGHT"] ?? ""),
      let url = URL(string: env["SIGIL_PREVIEW_URL"] ?? "") else { exit(2) }
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                      styleMask: [.titled,.closable,.resizable,.miniaturizable],
                      backing: .buffered, defer: false)
window.title = "SIGIL · Web preview"
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
let view = WKWebView(frame: window.contentView!.bounds, configuration: config)
view.autoresizingMask = [.width,.height]
view.allowsBackForwardNavigationGestures = true
if #available(macOS 13.3, *) { view.isInspectable = true }
window.contentView = view
let menu = NSMenu()
let parent = NSMenuItem()
menu.addItem(parent)
let actions = NSMenu()
let controller = BrowserActions(view)
parent.submenu = actions
actions.addItem(withTitle: "Reload", action: #selector(BrowserActions.refresh(_:)), keyEquivalent: "r").target = controller
actions.addItem(withTitle: "Back", action: #selector(BrowserActions.back(_:)), keyEquivalent: "[").target = controller
actions.addItem(withTitle: "Forward", action: #selector(BrowserActions.forward(_:)), keyEquivalent: "]").target = controller
actions.addItem(withTitle: "Quit preview", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
app.mainMenu = menu
let observer = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) { _ in app.terminate(nil) }
window.center()
window.makeKeyAndOrderFront(nil)
view.load(URLRequest(url: url))
app.activate(ignoringOtherApps: true)
app.run()
