$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$result = @{ ok = $false; phase = 'prepare'; printer = ''; printer_supported = $false; printer_warning = ''; sent = @(); current = ''; error = '' }
$excel = $null
$book = $null
$script:english = $false
# Chọn thông báo theo ngôn ngữ giao diện (lang = 'vi' | 'en').
function T([string]$vi, [string]$en) { if ($script:english) { $en } else { $vi } }
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $script:english = $request.lang -eq 'en'
    $excel = New-Object -ComObject Excel.Application
    $excel.Visible = $false
    $excel.DisplayAlerts = $false
    $excel.EnableEvents = $false
    $excel.AskToUpdateLinks = $false
    $excel.AutomationSecurity = 3
    if ($request.target -eq 'pdf') {
        $result.printer = 'PDF'
        $result.printer_supported = $true
    } else {
        $name = [string]$request.printer_name
        if (-not [string]::IsNullOrWhiteSpace($name)) {
            # Excel chỉ đổi máy in khi đã có workbook mở và tên có dạng "<máy in> on <cổng>".
            $selected = $false
            $candidates = @()
            $device = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Devices' -ErrorAction SilentlyContinue).$name
            if ($device -and ([string]$device).Contains(',')) {
                $candidates += '{0} on {1}' -f $name, ([string]$device).Split(',')[1]
            }
            $candidates += @(0..99 | ForEach-Object { '{0} on Ne{1:D2}:' -f $name, $_ })
            $blank = $excel.Workbooks.Add()
            try {
                foreach ($candidate in $candidates) {
                    try { $excel.ActivePrinter = $candidate; $selected = $true; break } catch { }
                }
            } finally {
                [void]$blank.Close($false)
            }
            if (-not $selected) {
                throw (T "Excel không chọn được máy in '$name'. Kiểm tra máy in trong Windows." "Excel could not select printer '$name'. Check the printer in Windows.")
            }
        }
        $result.printer = [string]$excel.ActivePrinter
        if ([string]::IsNullOrWhiteSpace($result.printer)) {
            throw (T 'Excel không có máy in mặc định. Hãy chọn máy in hoặc dùng Xuất PDF (kiểm thử).' 'Excel has no default printer. Choose a printer or use Export PDF (test).')
        }
        $printer = @(Get-CimInstance Win32_Printer | Where-Object {
            $result.printer.StartsWith([string]$_.Name, [System.StringComparison]::OrdinalIgnoreCase) -and
            ($result.printer.Length -eq $_.Name.Length -or [char]::IsWhiteSpace($result.printer[$_.Name.Length]))
        } | Sort-Object { $_.Name.Length } -Descending | Select-Object -First 1)
        if ($printer.Count -ne 1) {
            throw (T "Không xác định được máy in của Excel '$($result.printer)' trong Windows." "Could not find Excel's printer '$($result.printer)' in Windows.")
        }
        $port = [string]$printer[0].PortName
        if ($port -eq 'PORTPROMPT:' -or $port -like 'SHRFAX*' -or $printer[0].Name -match 'OneNote') {
            $result.printer_warning = T 'Máy in ảo này cần hộp thoại lưu file nên không in tự động được. Hãy chọn máy in vật lý, hoặc chọn "Xuất PDF (kiểm thử)" để xem kết quả dưới dạng PDF.' 'This virtual printer needs a save dialog and cannot print automatically. Choose a physical printer, or choose "Export PDF (test)" to review the output as PDF.'
        } else {
            $result.printer_supported = $true
        }
        if ($request.mode -eq 'print' -and $request.expected_printer -ne $result.printer) {
            throw (T 'Máy in đã thay đổi. Hãy xem trước lại trước khi in.' 'The printer changed. Preview again before printing.')
        }
        if ($request.mode -eq 'print' -and -not $result.printer_supported) {
            throw $result.printer_warning
        }
    }
    $pdfFiles = @{}
    if ($request.mode -eq 'pdf') {
        $folder = [string]$request.pdf_folder
        if ([string]::IsNullOrWhiteSpace($folder) -or -not (Test-Path -LiteralPath $folder -PathType Container)) {
            throw (T "Thư mục xuất PDF không tồn tại: $folder" "The PDF export folder does not exist: $folder")
        }
        $invalid = [System.IO.Path]::GetInvalidFileNameChars()
        foreach ($job in $request.jobs) {
            $base = "$($job.batch)_$($job.document)_$($job.version)"
            foreach ($c in $invalid) { $base = $base.Replace([string]$c, '_') }
            $file = Join-Path $folder "$base.pdf"
            if ($pdfFiles.ContainsValue($file)) { throw (T "Trùng tên file PDF $file." "Duplicate PDF file name $file.") }
            if (Test-Path -LiteralPath $file) {
                throw (T "File $file đã tồn tại. Hãy chọn thư mục khác hoặc xóa file cũ; ứng dụng không ghi đè." "File $file already exists. Choose another folder or delete the old file; the app does not overwrite files.")
            }
            $pdfFiles[$job.copy] = $file
        }
    }
    foreach ($job in $request.jobs) {
        $result.current = "$($job.batch) / $($job.document)"
        $book = $excel.Workbooks.Open([string]$job.copy, 0, $false)
        if ($job.check_version) {
            $cell = $book.Worksheets.Item([string]$job.version_sheet).Range([string]$job.version_cell).MergeArea.Cells.Item(1, 1)
            if ([string]$cell.Value2 -cne [string]$job.version) {
                throw (T "Version tại $($job.version_sheet)!$($job.version_cell) không khớp '$($job.version)'; thực tế '$($cell.Value2)'." "Version at $($job.version_sheet)!$($job.version_cell) does not match '$($job.version)'; found '$($cell.Value2)'.")
            }
        }
        foreach ($sheet in $job.sheets) {
            $null = $book.Worksheets.Item([string]$sheet)
        }
        $targets = @{}
        foreach ($write in $job.writes) {
            $result.current = "$($job.batch) / $($job.document) / $($write.sheet)!$($write.cell)"
            $cell = $book.Worksheets.Item([string]$write.sheet).Range([string]$write.cell).MergeArea.Cells.Item(1, 1)
            $key = "$($write.sheet)!$($cell.Address($false, $false))"
            if ($targets.ContainsKey($key)) { throw (T "Nhiều ánh xạ cùng ô gộp $key." "Several mappings target merged cell $key.") }
            $targets[$key] = $true
            switch ($write.kind) {
                'text' {
                    $value = "'" + [string]$write.value
                    $null = $cell.GetType().InvokeMember('Value2', [System.Reflection.BindingFlags]::SetProperty, $null, $cell, @($value))
                }
                'number' {
                    $value = [double]::Parse([string]$write.value, [System.Globalization.CultureInfo]::InvariantCulture)
                    $null = $cell.GetType().InvokeMember('Value2', [System.Reflection.BindingFlags]::SetProperty, $null, $cell, @($value))
                }
                'date' {
                    $date = [datetime]::ParseExact([string]$write.value, 'yyyy-MM-dd', [System.Globalization.CultureInfo]::InvariantCulture)
                    $null = $cell.GetType().InvokeMember('Value2', [System.Reflection.BindingFlags]::SetProperty, $null, $cell, @($date.ToOADate()))
                    $cell.NumberFormat = [string]$write.format
                }
                'formula' { $cell.Formula = [string]$write.value }
                'clear' { [void]$cell.ClearContents() }
                default { throw (T "Loại dữ liệu không hợp lệ: $($write.kind)" "Invalid data type: $($write.kind)") }
            }
        }
        [void]$book.Save()
        [void]$book.Close($false)
        $book = $null
    }
    if ($request.mode -eq 'print') {
        $result.phase = 'print'
        foreach ($job in $request.jobs) {
            $result.current = "$($job.batch) / $($job.document) / " + (T 'mở bản sao' 'opening copy')
            $book = $excel.Workbooks.Open([string]$job.copy, 0, $true)
            foreach ($sheet in $job.sheets) {
                $result.current = "$($job.batch) / $($job.document) / $sheet"
                [void]$book.Worksheets.Item([string]$sheet).PrintOut()
                $result.sent += $result.current
            }
            [void]$book.Close($false)
            $book = $null
        }
    }
    if ($request.mode -eq 'pdf') {
        $result.phase = 'pdf'
        foreach ($job in $request.jobs) {
            $result.current = "$($job.batch) / $($job.document) / " + (T 'xuất PDF' 'exporting PDF')
            $book = $excel.Workbooks.Open([string]$job.copy, 0, $true)
            $first = $true
            foreach ($sheet in $job.sheets) {
                $ws = $book.Worksheets.Item([string]$sheet)
                if ($first) { [void]$ws.Select(); $first = $false } else { [void]$ws.Select($false) }
            }
            $file = [string]$pdfFiles[$job.copy]
            [void]$excel.ActiveSheet.ExportAsFixedFormat(0, $file)
            $result.sent += $file
            [void]$book.Close($false)
            $book = $null
        }
    }
    $result.current = ''
    $result.ok = $true
} catch {
    $result.error = $_.Exception.Message
} finally {
    if ($null -ne $book) {
        try { [void]$book.Close($false) } catch { $result.ok = $false; $result.error += (T " Lỗi đóng workbook: " " Error closing workbook: ") + $_.Exception.Message }
    }
    if ($null -ne $excel) {
        try { [void]$excel.Quit() } catch { $result.ok = $false; $result.error += (T " Lỗi đóng Excel: " " Error closing Excel: ") + $_.Exception.Message }
    }
}
$result | ConvertTo-Json -Compress -Depth 10
