# 只使用 Windows 本机识别语言，每个文件返回一行 JSON，保留各行文字和空格。
$ErrorActionPreference='Stop'
[Console]::InputEncoding=[Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null=[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null=[Windows.Storage.Streams.IRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
$null=[Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
$null=[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
$engine=[Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if(!$engine){throw 'OCR unavailable'}
$method=[System.WindowsRuntimeSystemExtensions].GetMethods()|Where-Object {$_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation' + [char]96 + '1'}|Select-Object -First 1
function Wait-RackOcr($op,[Type]$type) {
    $task=$method.MakeGenericMethod($type).Invoke($null,@($op))
    if(!$task.Wait(12000)){throw 'OCR timeout'}
    $task.Result
}
while($null -ne ($line=[Console]::ReadLine())){
    $stream=$null
    $bitmap=$null
    try {
        $file=Wait-RackOcr ([Windows.Storage.StorageFile]::GetFileFromPathAsync($line)) ([Windows.Storage.StorageFile])
        $stream=Wait-RackOcr ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
        $decoder=Wait-RackOcr ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
        if(([long]$decoder.PixelWidth)*$decoder.PixelHeight -gt 80000000){throw 'Oversize'}
        $transform=New-Object Windows.Graphics.Imaging.BitmapTransform
        $scale=[Math]::Min(1.0,([Math]::Min(4096,[int][Windows.Media.Ocr.OcrEngine]::MaxImageDimension)/[Math]::Max($decoder.PixelWidth,$decoder.PixelHeight)))
        $transform.ScaledWidth=[uint32][Math]::Max(1.0,$decoder.PixelWidth*$scale)
        $transform.ScaledHeight=[uint32][Math]::Max(1.0,$decoder.PixelHeight*$scale)
        $op=$decoder.GetSoftwareBitmapAsync([Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8,[Windows.Graphics.Imaging.BitmapAlphaMode]::Premultiplied,$transform,[Windows.Graphics.Imaging.ExifOrientationMode]::RespectExifOrientation,[Windows.Graphics.Imaging.ColorManagementMode]::DoNotColorManage)
        $bitmap=Wait-RackOcr $op ([Windows.Graphics.Imaging.SoftwareBitmap])
        $result=Wait-RackOcr ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
        $recognized = ($result.Lines | ForEach-Object { $_.Text }) -join [Environment]::NewLine
        [Console]::WriteLine('OK '+(ConvertTo-Json -InputObject ([string]$recognized) -Compress))
    } catch {
        [Console]::WriteLine('FAIL')
    } finally {
        if($bitmap){$bitmap.Dispose()}
        if($stream){$stream.Dispose()}
    }
}
