import Foundation
import Vision
import CoreImage
import CoreVideo
import ImageIO
import UniformTypeIdentifiers

// Local-only Vision inference. Each frame has one optional face and a person mask.
@available(macOS 12.0, *)
func run() throws {
    let input = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    let output = URL(fileURLWithPath: CommandLine.arguments[2], isDirectory: true)
    let context = CIContext(options: [.cacheIntermediates: false])
    let fileManager = FileManager.default
    let frames = try fileManager.contentsOfDirectory(at: input, includingPropertiesForKeys: nil)
        .filter { $0.pathExtension == "jpg" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
    var records: [[String: Any]] = []
    let maskRequest = VNGeneratePersonSegmentationRequest()
    maskRequest.qualityLevel = .balanced
    maskRequest.outputPixelFormat = kCVPixelFormatType_OneComponent8
    let faceRequest = VNDetectFaceRectanglesRequest()
    for frame in frames {
        try autoreleasepool {
            let handler = VNImageRequestHandler(url: frame, orientation: .up, options: [:])
            try handler.perform([maskRequest, faceRequest])
            guard let mask = maskRequest.results?.first?.pixelBuffer else {
                throw NSError(domain: "NeoLipSync", code: 1, userInfo: [NSLocalizedDescriptionKey: "Person mask unavailable"])
            }
            let image = CIImage(cvPixelBuffer: mask)
            guard let cg = context.createCGImage(image, from: image.extent),
                  let dest = CGImageDestinationCreateWithURL(output.appendingPathComponent(frame.deletingPathExtension().lastPathComponent + ".png") as CFURL, UTType.png.identifier as CFString, 1, nil)
            else { throw NSError(domain: "NeoLipSync", code: 2) }
            CGImageDestinationAddImage(dest, cg, nil)
            guard CGImageDestinationFinalize(dest) else { throw NSError(domain: "NeoLipSync", code: 3) }
            let faces = (faceRequest.results ?? []).map { face -> [Double] in
                let b = face.boundingBox
                return [Double(b.minX), Double(1-b.maxY), Double(b.width), Double(b.height)]
            }
            records.append(["frame": frame.lastPathComponent, "faces": faces])
        }
    }
    let data = try JSONSerialization.data(withJSONObject: records)
    try data.write(to: output.appendingPathComponent("faces.json"), options: .atomic)
}
guard CommandLine.arguments.count == 3 else { fatalError("Usage: vision-mask FRAME_DIR MASK_DIR") }
if #available(macOS 12.0, *) {
    do { try run() } catch { fputs("Vision person segmentation failed: \(error)\n", stderr); exit(1) }
} else {
    fputs("Video extraction requires macOS 12 or later.\n", stderr)
    exit(1)
}
