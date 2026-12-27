import SwiftUI

@main
struct Probe: App {
    var body: some Scene {
        WindowGroup {
            Text("SIGIL simulator test")
                .onAppear {
                    do {
                        let result = URL.documentsDirectory.appending(path: "ready.txt")
                        try Data("view appeared".utf8).write(to: result, options: .atomic)
                    } catch {
                        assertionFailure(error.localizedDescription)
                    }
                }
        }
    }
}
