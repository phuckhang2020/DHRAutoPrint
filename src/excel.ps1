$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$result = @{ ok = $false; phase = 'prepare'; printer = ''; printer_supported = $false; printer_warning = ''; sent = @(); pages = @(); warnings = @(); current = ''; error = '' }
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
            # Issue Date: giữ định dạng ngày có sẵn trong template; ô General/Text thì dùng định dạng Family.
            $current = [string]$cell.MergeArea.Cells.Item(1, 1).NumberFormat
            if (-not ($write.keep_format -and $current -and $current -ne 'General' -and $current -ne '@')) {
                $cell.NumberFormat = [string]$write.format
            }
        }
        'formula' { $cell.Formula = [string]$write.value }
        'clear' { [void]$cell.MergeArea.ClearContents() }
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
# Thay mã &N (tổng số trang) trong header/footer bằng số cố định; giữ nguyên "&&" (ký tự & thật).
function Set-TotalPages([string]$text, [int]$total) {
    if ([string]::IsNullOrEmpty($text) -or -not $text.Contains('&')) { return $text }
    $out = New-Object System.Text.StringBuilder
    $i = 0
    while ($i -lt $text.Length) {
        $c = $text[$i]
        if ($c -eq '&' -and $i + 1 -lt $text.Length) {
            $next = $text[$i + 1]
            if ($next -eq '&') { [void]$out.Append('&&'); $i += 2; continue }
            if ($next -ceq 'N' -or $next -ceq 'n') {
                # Số ngay sau mã cỡ chữ (&14) sẽ bị Excel hiểu thành cỡ chữ: chèn khoảng trắng.
                if ($out.ToString() -match '&\d+$') { [void]$out.Append(' ') }
                [void]$out.Append([string]$total)
                $i += 2
                continue
            }
        }
        [void]$out.Append($c)
        $i++
    }
    $out.ToString()
}
function Test-PageCodes([string]$text) { ($text -replace '&&', '') -match '&[PpNn]' }
# Đánh số trang liên tục cho mọi sheet được in của một tài liệu: mỗi sheet bắt đầu từ trang
# tiếp theo (FirstPageNumber) và &N thành tổng số trang. Không phụ thuộc việc Excel hay máy in
# tách các sheet thành nhiều lệnh in (thiết lập máy in khác nhau giữa các sheet).
# Đếm số trang in của một sheet. Excel phân trang "lười": sheet chưa từng được kích hoạt
# (nhất là khi máy in mặc định là máy in mạng) có thể trả 0, nên khi đó kích hoạt sheet và
# bật Page Break Preview để buộc phân trang rồi đếm lại. Trả -1 nếu vẫn không đếm được.
function Read-PageCount($ws) {
    try {
        $ps = $ws.PageSetup
        # Đọc thiết lập trước để Excel áp xong các thay đổi PageSetup đang chờ.
        $null = $ps.Zoom; $null = $ps.FitToPagesWide; $null = $ps.FitToPagesTall
        [int]$ps.Pages.Count
    } catch { 0 }
}
# Excel phân trang bất đồng bộ: Pages.Count đọc ngay sau khi đổi thiết lập trang có thể còn là
# kết quả phân trang cũ. Chỉ nhận khi hai lần đọc liên tiếp trùng nhau; nếu không ổn định
# hoặc = 0 thì kích hoạt sheet và hỏi GET.DOCUMENT(50) (số trang sẽ in của sheet đang chọn).
function Get-PageCount($ws) {
    $previous = Read-PageCount $ws
    for ($i = 0; $i -lt 5; $i++) {
        Start-Sleep -Milliseconds 150
        $count = Read-PageCount $ws
        if ($count -gt 0 -and $count -eq $previous) { return $count }
        $previous = $count
    }
    $count = 0
    $window = $null
    try {
        [void]$ws.Activate()
        $count = [int]$excel.ExecuteExcel4Macro('GET.DOCUMENT(50)')
        if ($count -le 0) {
            $window = $excel.ActiveWindow
            $window.View = 2
            $count = Read-PageCount $ws
        }
    } catch {
        $count = 0
    } finally {
        if ($null -ne $window) { try { $window.View = 1 } catch { } }
    }
    if ($count -gt 0) { $count } else { -1 }
}
$headerNames = 'LeftHeader', 'CenterHeader', 'RightHeader', 'LeftFooter', 'CenterFooter', 'RightFooter'
# Header/footer gốc (trước khi thay &N) của các sheet trong tài liệu, theo từng sheet:
# khoá "main.<tên>", "even.<tên>", "first.<tên>" → text.
function Get-HeaderTexts($book, $job) {
    $all = @()
    foreach ($sheet in $job.sheets) {
        $ps = $book.Worksheets.Item([string]$sheet).PageSetup
        $texts = @{}
        foreach ($name in $headerNames) { $texts["main.$name"] = [string]$ps.$name }
        if ($ps.OddAndEvenPagesHeaderFooter) {
            foreach ($name in $headerNames) { $texts["even.$name"] = [string]$ps.EvenPage.$name.Text }
        }
        if ($ps.DifferentFirstPageHeaderFooter) {
            foreach ($name in $headerNames) { $texts["first.$name"] = [string]$ps.FirstPage.$name.Text }
        }
        $all += , $texts
    }
    , $all
}
# Gán số trang bắt đầu của từng sheet và thay &N bằng tổng số trang (từ text gốc).
function Write-PageNumbers($book, $job, $counts, $texts) {
    $total = ($counts | Measure-Object -Sum).Sum
    $communication = $true
    try { $excel.PrintCommunication = $false } catch { $communication = $false }
    try {
        $offset = 0
        for ($i = 0; $i -lt $counts.Count; $i++) {
            $ps = $book.Worksheets.Item([string]$job.sheets[$i]).PageSetup
            $ps.FirstPageNumber = $offset + 1
            foreach ($key in $texts[$i].Keys) {
                $text = [string]$texts[$i][$key]
                if (-not (Test-PageCodes $text)) { continue }
                $part, $name = $key.Split('.')
                $value = Set-TotalPages $text $total
                switch ($part) {
                    'main' { $ps.$name = $value }
                    'even' { $ps.EvenPage.$name.Text = $value }
                    'first' { $ps.FirstPage.$name.Text = $value }
                }
            }
            $offset += $counts[$i]
        }
    } finally {
        if ($communication) { $excel.PrintCommunication = $true }
    }
}
function Get-JobPageCounts($book, $job) {
    $counts = @()
    $active = $book.ActiveSheet
    foreach ($sheet in $job.sheets) { $counts += Get-PageCount $book.Worksheets.Item([string]$sheet) }
    # Trả lại sheet đang chọn ban đầu (Get-PageCount có thể đã kích hoạt sheet khác).
    if ($null -ne $active) { try { [void]$active.Activate() } catch { } }
    , $counts
}
# Số trang đã dùng để đánh số của từng bản sao (pha chuẩn bị) cùng header/footer gốc.
$script:pageNumbers = @{}
# Số trang khai báo trong cấu hình cho từng sheet được in; $null nếu chưa khai báo đủ.
function Get-DeclaredCounts($job) {
    $declared = @($job.page_counts | Where-Object { $null -ne $_ } | ForEach-Object { [int]$_ })
    if ($declared.Count -gt 0 -and $declared.Count -eq @($job.sheets).Count) { , $declared } else { $null }
}
function Set-PageNumbers($book, $job) {
    $declared = Get-DeclaredCounts $job
    $counts = if ($null -ne $declared) { $declared } else { Get-JobPageCounts $book $job }
    if (@($job.sheets).Count -eq 1) {
        # In một sheet: Excel tự điền &N đúng với số trang thật, không cần đếm trước.
        $result.pages += [pscustomobject]@{ batch = [string]$job.batch; document = [string]$job.document; sheet = [string]$job.sheets[0]; count = @($counts)[0] }
        $book.Worksheets.Item([string]$job.sheets[0]).PageSetup.FirstPageNumber = 1
        return
    }
    for ($i = 0; $i -lt $counts.Count; $i++) {
        $result.pages += [pscustomobject]@{ batch = [string]$job.batch; document = [string]$job.document; sheet = [string]$job.sheets[$i]; count = $counts[$i] }
    }
    if (@($counts | Where-Object { $_ -le 0 }).Count) {
        $result.warnings += (T "Không đếm được số trang của $($job.document); số trang in theo template." "Could not count the pages of $($job.document); page numbers follow the template.")
        return
    }
    $texts = Get-HeaderTexts $book $job
    # Số trang khai báo là cố định: không đếm lại khi in.
    if ($null -eq $declared) { $script:pageNumbers[[string]$job.copy] = @{ counts = $counts; texts = $texts } }
    Write-PageNumbers $book $job $counts $texts
}
# Ngay trước khi in/xuất PDF: đếm lại số trang trên bản sao vừa mở; nếu khác lần đếm ở pha
# chuẩn bị thì đánh số lại (chỉ trong bộ nhớ) để tổng &N khớp số trang thật.
function Confirm-PageNumbers($book, $job) {
    $saved = $script:pageNumbers[[string]$job.copy]
    if ($null -eq $saved) { return }
    $counts = Get-JobPageCounts $book $job
    if (@($counts | Where-Object { $_ -le 0 }).Count) { return }
    if (($counts -join ',') -eq ($saved.counts -join ',')) { return }
    Write-PageNumbers $book $job $counts $saved.texts
    $before = ($saved.counts | Measure-Object -Sum).Sum
    $after = ($counts | Measure-Object -Sum).Sum
    $result.warnings += (T "$($job.batch) / $($job.document): số trang đếm lại khi in khác lần đầu ($before → $after); đã đánh số lại theo $after trang." "$($job.batch) / $($job.document): the page count at print time differs from the first count ($before → $after); page numbers were redone for $after pages.")
}
# Đếm nhanh số trang của PDF do Excel xuất (ứng dụng đếm lại bằng lopdf).
function Get-PdfPageCount([string]$path) {
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($path))
    [regex]::Matches($text, '/Type\s*/Page[^s]').Count
}
# Bước kiểm tra: xuất tài liệu nhiều sheet ra PDF tạm để ứng dụng đối chiếu với số trang khai
# báo; tổng bị lệch thì xuất thêm từng sheet để biết sheet nào lệch.
function Export-PageCheck($book, $job) {
    $declared = Get-DeclaredCounts $job
    if ($null -eq $declared -or $declared.Count -lt 2) { return }
    $active = $book.ActiveSheet
    $file = [System.IO.Path]::ChangeExtension([string]$job.copy, '.check.pdf')
    Select-JobSheets $book $job
    [void]$excel.ActiveSheet.ExportAsFixedFormat(0, $file)
    [void]$active.Select()
    if ((Get-PdfPageCount $file) -eq ($declared | Measure-Object -Sum).Sum) { return }
    for ($i = 0; $i -lt $declared.Count; $i++) {
        $part = [System.IO.Path]::ChangeExtension([string]$job.copy, ".sheet$i.pdf")
        [void]$book.Worksheets.Item([string]$job.sheets[$i]).ExportAsFixedFormat(0, $part)
    }
}
# In 2 mặt: đổi DEVMODE mặc định theo người dùng của máy in (PRINTER_INFO_9, không cần quyền
# admin, không đổi cấu hình máy in dùng chung) rồi khôi phục khi kết thúc.
$duplexSource = @'
using System;
using System.Runtime.InteropServices;
public static class DhrDuplex {
    [StructLayout(LayoutKind.Sequential)]
    struct PrinterDefaults { public IntPtr Datatype; public IntPtr DevMode; public int Access; }
    [DllImport("winspool.drv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool OpenPrinterW(string name, out IntPtr handle, ref PrinterDefaults defaults);
    [DllImport("winspool.drv", SetLastError = true)]
    static extern bool ClosePrinter(IntPtr handle);
    [DllImport("winspool.drv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool GetPrinterW(IntPtr handle, int level, IntPtr buffer, int size, out int needed);
    [DllImport("winspool.drv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool SetPrinterW(IntPtr handle, int level, IntPtr buffer, int command);
    [DllImport("winspool.drv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern int DocumentPropertiesW(IntPtr hwnd, IntPtr handle, string name, IntPtr output, IntPtr input, int mode);
    [DllImport("winspool.drv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern int DeviceCapabilitiesW(string device, string port, short capability, IntPtr output, IntPtr devMode);
    const int DM_OUT_BUFFER = 2, DM_IN_BUFFER = 8, DM_DUPLEX = 0x1000, OFFSET_FIELDS = 72, OFFSET_DUPLEX = 94;

    static IntPtr Open(string name) {
        var defaults = new PrinterDefaults { Access = 8 };
        IntPtr handle;
        if (!OpenPrinterW(name, out handle, ref defaults)) throw new System.ComponentModel.Win32Exception();
        return handle;
    }
    public static bool Supports(string name, string port) {
        return DeviceCapabilitiesW(name, port, 7, IntPtr.Zero, IntPtr.Zero) == 1;
    }
    // DEVMODE theo người dùng hiện tại (null = chưa có, đang dùng mặc định của máy in).
    public static byte[] Current(string name) {
        IntPtr handle = Open(name);
        try {
            int needed;
            GetPrinterW(handle, 9, IntPtr.Zero, 0, out needed);
            if (needed <= 0) return null;
            IntPtr buffer = Marshal.AllocHGlobal(needed);
            try {
                if (!GetPrinterW(handle, 9, buffer, needed, out needed)) throw new System.ComponentModel.Win32Exception();
                IntPtr devMode = Marshal.ReadIntPtr(buffer);
                if (devMode == IntPtr.Zero) return null;
                int size = (ushort)Marshal.ReadInt16(devMode, 68) + (ushort)Marshal.ReadInt16(devMode, 70);
                var bytes = new byte[size];
                Marshal.Copy(devMode, bytes, 0, size);
                return bytes;
            } finally { Marshal.FreeHGlobal(buffer); }
        } finally { ClosePrinter(handle); }
    }
    public static void Restore(string name, byte[] devMode) {
        IntPtr handle = Open(name);
        IntPtr data = IntPtr.Zero;
        IntPtr info = Marshal.AllocHGlobal(IntPtr.Size);
        try {
            if (devMode != null) {
                data = Marshal.AllocHGlobal(devMode.Length);
                Marshal.Copy(devMode, 0, data, devMode.Length);
            }
            Marshal.WriteIntPtr(info, data);
            if (!SetPrinterW(handle, 9, info, 0)) throw new System.ComponentModel.Win32Exception();
        } finally {
            Marshal.FreeHGlobal(info);
            if (data != IntPtr.Zero) Marshal.FreeHGlobal(data);
            ClosePrinter(handle);
        }
    }
    // mode: 1 = 1 mặt, 2 = lật cạnh dài, 3 = lật cạnh ngắn.
    public static void Set(string name, short mode) {
        IntPtr handle = Open(name);
        try {
            int size = DocumentPropertiesW(IntPtr.Zero, handle, name, IntPtr.Zero, IntPtr.Zero, 0);
            if (size <= 0) throw new System.ComponentModel.Win32Exception();
            IntPtr devMode = Marshal.AllocHGlobal(size);
            IntPtr info = Marshal.AllocHGlobal(IntPtr.Size);
            try {
                if (DocumentPropertiesW(IntPtr.Zero, handle, name, devMode, IntPtr.Zero, DM_OUT_BUFFER) < 0) throw new System.ComponentModel.Win32Exception();
                Marshal.WriteInt32(devMode, OFFSET_FIELDS, Marshal.ReadInt32(devMode, OFFSET_FIELDS) | DM_DUPLEX);
                Marshal.WriteInt16(devMode, OFFSET_DUPLEX, mode);
                if (DocumentPropertiesW(IntPtr.Zero, handle, name, devMode, devMode, DM_IN_BUFFER | DM_OUT_BUFFER) < 0) throw new System.ComponentModel.Win32Exception();
                if (mode != 1 && Marshal.ReadInt16(devMode, OFFSET_DUPLEX) != mode) throw new InvalidOperationException("driver rejected duplex mode " + mode);
                Marshal.WriteIntPtr(info, devMode);
                if (!SetPrinterW(handle, 9, info, 0)) throw new System.ComponentModel.Win32Exception();
            } finally {
                Marshal.FreeHGlobal(info);
                Marshal.FreeHGlobal(devMode);
            }
        } finally { ClosePrinter(handle); }
    }
}
'@
$script:duplexPrinter = ''
$script:duplexSaved = $false
$script:duplexOriginal = $null
$script:duplexCurrent = ''
function Get-DuplexCode([string]$duplex) {
    switch ($duplex) { 'simplex' { return [int16]1 } 'long' { return [int16]2 } 'short' { return [int16]3 } }
    return $null
}
# Đặt chế độ 1/2 mặt của tài liệu lên máy in trước khi mở bản sao (bản sao đã bỏ thiết lập
# máy in riêng nên Excel lấy DEVMODE của máy in).
function Set-JobDuplex($job) {
    $code = Get-DuplexCode ([string]$job.duplex)
    if ([string]::IsNullOrEmpty($script:duplexPrinter) -or $null -eq $code -or $script:duplexCurrent -eq [string]$job.duplex) { return }
    try {
        if (-not $script:duplexSaved) {
            $script:duplexOriginal = [DhrDuplex]::Current($script:duplexPrinter)
            $script:duplexSaved = $true
        }
        [DhrDuplex]::Set($script:duplexPrinter, $code)
    } catch {
        throw (T "Không đặt được chế độ in 2 mặt cho máy in '$($script:duplexPrinter)': $($_.Exception.Message)" "Could not set duplex printing on printer '$($script:duplexPrinter)': $($_.Exception.Message)")
    }
    $script:duplexCurrent = [string]$job.duplex
    # Chọn lại máy in để Excel đọc lại DEVMODE vừa đặt.
    try {
        Set-ExcelPrinter $result.printer
    } catch {
        throw (T "Excel không chọn lại được máy in '$($result.printer)' sau khi đặt in 2 mặt: $($_.Exception.Message)" "Excel could not reselect printer '$($result.printer)' after setting duplex: $($_.Exception.Message)")
    }
}
# Excel chỉ cho đổi ActivePrinter khi đang có workbook mở: mở tạm một workbook trắng nếu cần.
function Set-ExcelPrinter([string]$name) {
    if ([int]$excel.Workbooks.Count -gt 0) { $excel.ActivePrinter = $name; return }
    $blank = $excel.Workbooks.Add()
    try { $excel.ActivePrinter = $name } finally { [void]$blank.Close($false) }
}
function Restore-Duplex {
    if (-not $script:duplexSaved) { return }
    $script:duplexSaved = $false
    [DhrDuplex]::Restore($script:duplexPrinter, $script:duplexOriginal)
}
# Chọn nhóm các sheet được in của tài liệu để in/xuất PDF một lần.
function Select-JobSheets($book, $job) {
    $first = $true
    foreach ($sheet in $job.sheets) {
        $ws = $book.Worksheets.Item([string]$sheet)
        if ($first) { [void]$ws.Select(); $first = $false } else { [void]$ws.Select($false) }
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
        if ($request.mode -eq 'print' -and -not [string]::IsNullOrEmpty([string]$request.expected_printer) -and $request.expected_printer -ne $result.printer) {
            throw (T 'Máy in đã thay đổi. Hãy xem trước lại trước khi in.' 'The printer changed. Preview again before printing.')
        }
        if ($request.mode -eq 'print' -and -not $result.printer_supported) {
            throw $result.printer_warning
        }
        if ($result.printer_supported -and @($request.jobs | Where-Object { -not [string]::IsNullOrEmpty([string]$_.duplex) }).Count) {
            Add-Type -TypeDefinition $duplexSource
            $script:duplexPrinter = [string]$printer[0].Name
            if (@($request.jobs | Where-Object { @('long', 'short') -contains [string]$_.duplex }).Count -and -not [DhrDuplex]::Supports($script:duplexPrinter, $port)) {
                throw (T "Máy in '$($script:duplexPrinter)' không hỗ trợ in 2 mặt. Hãy chọn máy in khác hoặc đổi thiết lập In 2 mặt của tài liệu." "Printer '$($script:duplexPrinter)' does not support duplex printing. Choose another printer or change the document's Duplex setting.")
            }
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
            if ($request.pdf_merge) {
                # Gộp theo batch: xuất từng tài liệu ra thư mục tạm, ứng dụng gộp sau.
                $pdfFiles[$job.copy] = [System.IO.Path]::ChangeExtension([string]$job.copy, '.pdf')
                continue
            }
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
        Set-JobDuplex $job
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
        $result.current = "$($job.batch) / $($job.document) / " + (T 'đánh số trang' 'page numbers')
        Set-PageNumbers $book $job
        if ($request.mode -eq 'validate') {
            $result.current = "$($job.batch) / $($job.document) / " + (T 'đối chiếu số trang' 'page count check')
            Export-PageCheck $book $job
        }
        [void]$book.Save()
        [void]$book.Close($false)
        $book = $null
    }
    if ($request.mode -eq 'print') {
        $result.phase = 'print'
        foreach ($job in $request.jobs) {
            $result.current = "$($job.batch) / $($job.document) / " + (T 'mở bản sao' 'opening copy')
            Set-JobDuplex $job
            $book = $excel.Workbooks.Open([string]$job.copy, 0, $true)
            $result.current = "$($job.batch) / $($job.document) / " + (T 'đánh số trang' 'page numbers')
            Confirm-PageNumbers $book $job
            # In mọi sheet của tài liệu trong một lệnh in, giống Xuất PDF.
            $result.current = "$($job.batch) / $($job.document)"
            Select-JobSheets $book $job
            [void]$excel.ActiveWindow.SelectedSheets.PrintOut()
            $result.sent += "$($job.batch) / $($job.document) (" + ($job.sheets -join ', ') + ')'
            [void]$book.Close($false)
            $book = $null
        }
    }
    if ($request.mode -eq 'pdf') {
        $result.phase = 'pdf'
        foreach ($job in $request.jobs) {
            $result.current = "$($job.batch) / $($job.document) / " + (T 'xuất PDF' 'exporting PDF')
            $book = $excel.Workbooks.Open([string]$job.copy, 0, $true)
            Confirm-PageNumbers $book $job
            Select-JobSheets $book $job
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
    try { Restore-Duplex } catch { $result.ok = $false; $result.error += (T " Lỗi khôi phục thiết lập máy in: " " Error restoring the printer settings: ") + $_.Exception.Message }
    if ($null -ne $excel) {
        try { [void]$excel.Quit() } catch { $result.ok = $false; $result.error += (T " Lỗi đóng Excel: " " Error closing Excel: ") + $_.Exception.Message }
    }
}
$result | ConvertTo-Json -Compress -Depth 10
