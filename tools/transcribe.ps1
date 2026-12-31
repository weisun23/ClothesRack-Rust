# 仅读取用户指定的本机 WAV，使用 Windows 已安装的离线听写引擎。
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Speech
$voices = @([System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers())
if (!$voices.Count) { exit 3 }
$selected = $voices | Where-Object { $_.Culture.Name -eq [cultureinfo]::CurrentUICulture.Name } | Select-Object -First 1
if (!$selected) { $selected = $voices[0] }
$reader = [System.Speech.Recognition.SpeechRecognitionEngine]::new($selected)
try {
    $reader.SetInputToWaveFile($env:CLOTHESRACK_WAVE)
    $reader.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
    $reader.InitialSilenceTimeout = [TimeSpan]::FromMinutes(3)
    $reader.EndSilenceTimeout = [TimeSpan]::FromMilliseconds(550)
    $reader.EndSilenceTimeoutAmbiguous = [TimeSpan]::FromSeconds(1)
    # 文件结尾 AudioFormat 清空。短暂停顿、识别不到的片段和停止状态都不能当成文件末尾。
    do {
        $item = $reader.Recognize()
        if ($null -ne $item -and $item.Text) { [Console]::WriteLine($item.Text) }
    } while ($null -ne $reader.AudioFormat)
} finally {
    $reader.Dispose()
}
