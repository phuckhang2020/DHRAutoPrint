$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$result = @{ ok = $false; phase = 'prepare'; printer = ''; printer_supported = $false; printer_warning = ''; sent = @(); current = ''; error = '' }
$excel = $null
$book = $null
$script:english = $false
# Chọn thông báo theo ngôn ngữ giao diện (lang = 'vi' | 'en').
function T([string]$vi, [string]$en) { if ($script:english) { $en } else { $vi } }
# Ghi một giá trị vào một ô theo kiểu dữ liệu của lệnh ghi.
function Set-CellValue($cell, $write) {
    switch ([string]$write.kind) {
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
# Áp định dạng ô lưu trong cấu hình (chỉ các thuộc tính có giá trị) lên từng vùng gộp
# của ô/vùng ánh xạ (áp lên vùng cắt ngang ô gộp làm Excel đặt font sai).
function Set-CellStyle($range, $style, [string]$kind) {
    if ($null -eq $style) { return }
    $seen = @{}
    foreach ($item in $range.Cells) {
        $area = $item.MergeArea
        $key = [string]$area.Address($false, $false)
        if ($seen.ContainsKey($key)) { continue }
        $seen[$key] = $true
        Set-AreaStyle $area $style $kind
    }
}
function Set-AreaStyle($range, $style, [string]$kind) {
    $font = $range.Font
    if (-not [string]::IsNullOrWhiteSpace([string]$style.font_name)) { $font.Name = [string]$style.font_name }
    if ($null -ne $style.font_size) { $font.Size = [double]$style.font_size }
    if ($null -ne $style.bold) { $font.Bold = [bool]$style.bold }
    if ($null -ne $style.italic) { $font.Italic = [bool]$style.italic }
    if ($null -ne $style.underline) { if ([bool]$style.underline) { $font.Underline = 2 } else { $font.Underline = -4142 } }
    $color = [string]$style.color
    if ($color -match '^#[0-9A-Fa-f]{6}$') {
        $r = [Convert]::ToInt32($color.Substring(1, 2), 16)
        $g = [Convert]::ToInt32($color.Substring(3, 2), 16)
        $b = [Convert]::ToInt32($color.Substring(5, 2), 16)
        $font.Color = [double]($r + $g * 256 + $b * 65536)
    }
    # Ô ngày giữ định dạng ngày theo Family.
    if ($kind -ne 'date' -and -not [string]::IsNullOrWhiteSpace([string]$style.number_format)) { $range.NumberFormat = [string]$style.number_format }
    switch ([string]$style.h_align) { 'left' { $range.HorizontalAlignment = -4131 } 'center' { $range.HorizontalAlignment = -4108 } 'right' { $range.HorizontalAlignment = -4152 } 'justify' { $range.HorizontalAlignment = -4130 } }
    switch ([string]$style.v_align) { 'top' { $range.VerticalAlignment = -4160 } 'center' { $range.VerticalAlignment = -4108 } 'bottom' { $range.VerticalAlignment = -4107 } }
    if ($null -ne $style.wrap) { $range.WrapText = [bool]$style.wrap }
}
# Áp thiết lập trang đã lưu trong cấu hình lên worksheet của bản sao.
function Set-PageSetup($ws, $setup) {
    $papers = @{ a4 = 9; a3 = 8; a5 = 11; letter = 1; legal = 5 }
    $ps = $ws.PageSetup
    $communication = $true
    try { $excel.PrintCommunication = $false } catch { $communication = $false }
    try {
        if (-not [string]::IsNullOrWhiteSpace([string]$setup.print_area)) { $ps.PrintArea = [string]$setup.print_area }
        switch ([string]$setup.orientation) {
            'portrait' { $ps.Orientation = 1 }
            'landscape' { $ps.Orientation = 2 }
        }
        if (-not [string]::IsNullOrWhiteSpace([string]$setup.paper)) {
            try { $ps.PaperSize = $papers[[string]$setup.paper] }
            catch { throw (T "Máy in không hỗ trợ khổ giấy $($setup.paper)." "The printer does not support paper size $($setup.paper).") }
        }
        switch ([string]$setup.fit) {
            'scale' { $ps.Zoom = [int]$setup.scale }
            'pages' {
                $ps.Zoom = $false
                if ($null -ne $setup.fit_wide) { $ps.FitToPagesWide = [int]$setup.fit_wide } else { $ps.FitToPagesWide = $false }
                if ($null -ne $setup.fit_tall) { $ps.FitToPagesTall = [int]$setup.fit_tall } else { $ps.FitToPagesTall = $false }
            }
        }
    } finally {
        if ($communication) { $excel.PrintCommunication = $true }
    }
    $rows = @($setup.row_breaks | Where-Object { $null -ne $_ })
    $columns = @($setup.col_breaks | Where-Object { -not [string]::IsNullOrWhiteSpace([string]$_) })
    if ($rows.Count -or $columns.Count) {
        # Thay toàn bộ ngắt trang thủ công của template bằng ngắt trang trong cấu hình.
        $ws.ResetAllPageBreaks()
        foreach ($row in $rows) { [void]$ws.HPageBreaks.Add($ws.Range("A$([int]$row)")) }
        foreach ($column in $columns) { [void]$ws.VPageBreaks.Add($ws.Range("$(([string]$column).Trim())1")) }
    }
}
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
            # Ô đơn hoặc vùng (A1:D3): ghi vào ô đầu của từng vùng gộp, mỗi vùng gộp một lần.
            $range = $book.Worksheets.Item([string]$write.sheet).Range([string]$write.cell)
            $seen = @{}
            $r1c1 = $null
            foreach ($item in $range.Cells) {
                $cell = $item.MergeArea.Cells.Item(1, 1)
                $key = "$($write.sheet)!$($cell.Address($false, $false))"
                if ($seen.ContainsKey($key)) { continue }
                $seen[$key] = $true
                if ($targets.ContainsKey($key)) { throw (T "Nhiều ánh xạ cùng ô $key (ô gộp hoặc vùng chồng lấn)." "Several mappings target cell $key (merged cell or overlapping range).") }
                $targets[$key] = $true
                if ($write.kind -eq 'formula' -and $null -ne $r1c1) {
                    # Giống kéo fill: dùng công thức R1C1 của ô đầu để tham chiếu tương đối tự dịch.
                    $cell.FormulaR1C1 = $r1c1
                    continue
                }
                Set-CellValue $cell $write
                if ($write.kind -eq 'formula') { $r1c1 = [string]$cell.FormulaR1C1 }
            }
            if ($null -ne $write.style) {
                $result.current = "$($job.batch) / $($job.document) / $($write.sheet)!$($write.cell) / " + (T 'định dạng ô' 'cell format')
                Set-CellStyle $range $write.style ([string]$write.kind)
            }
        }
        foreach ($page in @($job.pages)) {
            if ($null -eq $page) { continue }
            $result.current = "$($job.batch) / $($job.document) / $($page.sheet) / " + (T 'thiết lập trang' 'page setup')
            Set-PageSetup $book.Worksheets.Item([string]$page.sheet) $page.setup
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
