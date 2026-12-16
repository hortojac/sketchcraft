// photoscan: a folder of photos -> a textured 3D model, on this Mac, with Apple's Object Capture (no account, offline).
//   photoscan <photos folder> <output .usdz | folder for .obj> [preview|reduced|medium|full]
// Prints "progress 0.42" lines while it works, then "done <path>" or "error <message>".
import Foundation
import RealityKit

let args = CommandLine.arguments
// photoscan --check: can this Mac do it? (exit 0: yes, 3: no)
if args.count == 2, args[1] == "--check" {
    exit(PhotogrammetrySession.isSupported ? 0 : 3)
}
guard args.count >= 3 else {
    print("usage: photoscan <photos folder> <output.usdz | folder> [preview|reduced|medium|full]")
    exit(2)
}
let input = URL(fileURLWithPath: args[1], isDirectory: true)
let output = URL(fileURLWithPath: args[2])
let detail: PhotogrammetrySession.Request.Detail = {
    switch args.count > 3 ? args[3] : "reduced" {
    case "preview": return .preview
    case "medium": return .medium
    case "full": return .full
    default: return .reduced
    }
}()
guard PhotogrammetrySession.isSupported else {
    print("error this Mac can't run Object Capture (it needs Apple silicon or a supported GPU)")
    exit(3)
}
var config = PhotogrammetrySession.Configuration()
config.featureSensitivity = .high
config.sampleOrdering = .sequential
let session: PhotogrammetrySession
do { session = try PhotogrammetrySession(input: input, configuration: config) } catch {
    print("error \(error.localizedDescription)")
    exit(4)
}
Task {
    do {
        for try await out in session.outputs {
            switch out {
            case .requestProgress(_, let fraction):
                print(String(format: "progress %.3f", fraction)); fflush(stdout)
            case .requestComplete(_, _):
                print("done \(output.path)"); fflush(stdout)
            case .requestError(_, let e):
                print("error \(e.localizedDescription)"); fflush(stdout); exit(5)
            case .processingComplete:
                exit(0)
            case .invalidSample(let id, let reason):
                print("skipped photo \(id): \(reason)"); fflush(stdout)
            case .processingCancelled:
                print("error cancelled"); exit(6)
            default: break
            }
        }
    } catch {
        print("error \(error.localizedDescription)"); exit(7)
    }
}
do { try session.process(requests: [.modelFile(url: output, detail: detail)]) } catch {
    print("error \(error.localizedDescription)"); exit(8)
}
RunLoop.main.run()
