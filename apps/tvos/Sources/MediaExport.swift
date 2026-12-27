import Foundation
#if os(iOS)
import Photos
#endif

@_cdecl("giligili_save_media")
func saveMedia(_ request: UInt64, _ pathPtr: UnsafePointer<CChar>, _ isVideo: Bool) {
    let rawPath = String(cString: pathPtr)
    #if os(iOS)
    let fileURL = URL(fileURLWithPath: rawPath).standardizedFileURL
    guard FileManager.default.fileExists(atPath: fileURL.path) else {
        finishSaveMedia(request, ok: false, message: "导出文件不存在")
        return
    }
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
        guard status == .authorized || status == .limited else {
            finishSaveMedia(request, ok: false, message: "未获得相册写入权限")
            return
        }
        PHPhotoLibrary.shared().performChanges({
            if isVideo {
                PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: fileURL)
            } else {
                PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: fileURL)
            }
        }) { success, _ in
            if success {
                let message = isVideo ? "实况照片已保存到相册" : "原图已保存到相册"
                finishSaveMedia(request, ok: true, message: message)
            } else {
                finishSaveMedia(request, ok: false, message: "保存到相册失败")
            }
        }
    }
    #else
    _ = rawPath
    _ = isVideo
    finishSaveMedia(request, ok: false, message: "当前设备不支持保存到相册")
    #endif
}

private func finishSaveMedia(_ request: UInt64, ok: Bool, message: String) {
    message.withCString { pointer in
        giligili_save_media_result(request, ok, pointer)
    }
}
