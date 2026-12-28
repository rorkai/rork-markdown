import Darwin
import Foundation

let paths = CommandLine.arguments.dropFirst()
if paths.isEmpty {
    FileHandle.standardError.write(Data("Pass the paths of the documents to stream.\n".utf8))
    exit(1)
}
var transcript = ""
for path in paths {
    guard let contents = FileManager.default.contents(atPath: path) else {
        FileHandle.standardError.write(Data("Cannot read \(path).\n".utf8))
        exit(1)
    }
    let name = path.split(separator: "/").last.map(String.init) ?? path
    transcript += StreamTranscript.stream(name: name, text: Array(contents))
}
print(transcript, terminator: "")
