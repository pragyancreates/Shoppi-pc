# Capture a single local frame without creating a photo in the user's library.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.Capture.MediaCapture,Windows.Media.Capture,ContentType=WindowsRuntime]
$null = [Windows.Media.MediaProperties.ImageEncodingProperties,Windows.Media,ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
function Wait-CameraAction($action) {
    $task = [System.WindowsRuntimeSystemExtensions]::AsTask($action)
    if (!$task.Wait(10000)) { throw 'Camera timed out' }
}
$camera = [Windows.Media.Capture.MediaCapture]::new()
$stream = [Windows.Storage.Streams.InMemoryRandomAccessStream]::new()
try {
    $settings = [Windows.Media.Capture.MediaCaptureInitializationSettings,Windows.Media.Capture,ContentType=WindowsRuntime]::new()
    $settings.StreamingCaptureMode = 'Video'
    Wait-CameraAction ($camera.InitializeAsync($settings))
    Wait-CameraAction ($camera.CapturePhotoToStreamAsync([Windows.Media.MediaProperties.ImageEncodingProperties]::CreateJpeg(), $stream))
    $stream.Seek(0)
    [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($stream).CopyTo([Console]::OpenStandardOutput())
} finally {
    $stream.Dispose()
    $camera.Dispose()
}
