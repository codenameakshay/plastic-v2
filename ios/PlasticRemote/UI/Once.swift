import SwiftUI

/// Makes a value once, when it appears, and keeps it. A view's `init` runs again whenever the view around it
/// changes, so players and connections made there would start again and again.
struct Once<Value, Content: View>: View {
    let make: () -> Value
    @ViewBuilder let content: (Value) -> Content
    @State private var value: Value?

    var body: some View {
        ZStack {
            Theme.page.ignoresSafeArea()
            if let value { content(value) }
        }
        .onAppear { if value == nil { value = make() } }
    }
}
