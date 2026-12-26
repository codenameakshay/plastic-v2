import Foundation

nonisolated enum CommandSearch {
    /// True when each word of the query is somewhere in the command's texts.
    static func matches(_ query: String, _ texts: [String]) -> Bool {
        query.split(whereSeparator: \.isWhitespace).allSatisfy { word in
            texts.contains { $0.localizedStandardContains(word) }
        }
    }
}
