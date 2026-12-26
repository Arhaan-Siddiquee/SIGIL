import Cocoa
import WebKit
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
parent.submenu = actions
actions.addItem(withTitle: "Reload", action: #selector(WKWebView.reload(_:)), keyEquivalent: "r").target = view
actions.addItem(withTitle: "Back", action: #selector(WKWebView.goBack(_:)), keyEquivalent: "[").target = view
actions.addItem(withTitle: "Forward", action: #selector(WKWebView.goForward(_:)), keyEquivalent: "]").target = view
actions.addItem(withTitle: "Quit preview", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
app.mainMenu = menu
let observer = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) { _ in app.terminate(nil) }
window.center()
window.makeKeyAndOrderFront(nil)
view.load(URLRequest(url: url))
app.activate(ignoringOtherApps: true)
app.run()
