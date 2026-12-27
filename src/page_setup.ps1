$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
# Đọc thiết lập trang của các worksheet từ một bản sao workbook (chỉ đọc, không lưu).
$result = @{ ok = $false; sheets = @(); missing = @(); warnings = @(); formats = @(); overflow = @(); error = '' }
$excel = $null
$book = $null
$script:english = $false
function T([string]$vi, [string]$en) { if ($script:english) { $en } else { $vi } }
# Đọc định dạng ô đầu của một ô/vùng (giá trị hỗn hợp trả DBNull → bỏ qua).
function Get-CellFormat($cell) {
    $font = $cell.Font
    $format = [ordered]@{ font_name = ''; font_size = $null; bold = $null; italic = $null; underline = $null; color = ''; number_format = ''; h_align = ''; v_align = ''; wrap = $null }
    if ($font.Name -is [string]) { $format.font_name = [string]$font.Name }
    if ($font.Size -is [double]) { $format.font_size = [double]$font.Size }
    if ($font.Bold -is [bool]) { $format.bold = [bool]$font.Bold }
    if ($font.Italic -is [bool]) { $format.italic = [bool]$font.Italic }
    $underline = $font.Underline
    if ($underline -is [int] -or $underline -is [double]) { $format.underline = ([int]$underline -ne -4142) }
    $color = $font.Color
    if ($color -is [double] -or $color -is [int]) {
        $bgr = [int]$color
        $format.color = '#{0:X2}{1:X2}{2:X2}' -f ($bgr -band 0xFF), (($bgr -shr 8) -band 0xFF), (($bgr -shr 16) -band 0xFF)
    }
    if ($cell.NumberFormat -is [string]) { $format.number_format = [string]$cell.NumberFormat }
    switch ([int]$cell.HorizontalAlignment) { -4131 { $format.h_align = 'left' } -4108 { $format.h_align = 'center' } -4152 { $format.h_align = 'right' } -4130 { $format.h_align = 'justify' } }
    switch ([int]$cell.VerticalAlignment) { -4160 { $format.v_align = 'top' } -4108 { $format.v_align = 'center' } -4107 { $format.v_align = 'bottom' } }
    if ($cell.WrapText -is [bool]) { $format.wrap = [bool]$cell.WrapText }
    [pscustomobject]$format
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
    $book = $excel.Workbooks.Open([string]$request.path, 0, $true)
    $names = @($book.Worksheets | ForEach-Object { [string]$_.Name })
    if ($request.count_pages) {
        # Đếm số trang: áp thiết lập trang trong cấu hình rồi xuất từng sheet ra "<n>.pdf".
        for ($i = 0; $i -lt @($request.sheets).Count; $i++) {
            $name = [string]@($request.sheets)[$i]
            if ($names -notcontains $name) { $result.missing += $name; continue }
            $ws = $book.Worksheets.Item($name)
            $page = @($request.pages | Where-Object { $null -ne $_ -and $_.sheet -eq $name })
            if ($page.Count) { Set-PageSetup $ws $page[0].setup }
            # Ngắt cột tự động (xlPageBreakAutomatic = -4105): nội dung rộng hơn khổ giấy.
            if (@($ws.VPageBreaks | Where-Object { $_.Type -eq -4105 }).Count) { $result.overflow += $name }
            [void]$ws.ExportAsFixedFormat(0, (Join-Path ([System.IO.Path]::GetDirectoryName([string]$request.path)) "$i.pdf"))
        }
        $request.sheets = @()
    }
    foreach ($name in @($request.sheets)) {
        if ($names -notcontains [string]$name) { $result.missing += [string]$name; continue }
        $ws = $book.Worksheets.Item([string]$name)
        $ps = $ws.PageSetup
        $setup = [ordered]@{ print_area = ''; orientation = ''; paper = ''; fit = ''; scale = $null; fit_wide = $null; fit_tall = $null; row_breaks = @(); col_breaks = @() }
        $area = [string]$ps.PrintArea
        if ($area.Contains(',')) {
            $result.warnings += (T "$name có nhiều vùng in; vùng in được giữ theo template." "$name has several print areas; the print area is kept from the template.")
        } elseif ($area) {
            $setup.print_area = ($area.Substring($area.LastIndexOf('!') + 1)).Replace('$', '')
        }
        switch ([int]$ps.Orientation) { 1 { $setup.orientation = 'portrait' } 2 { $setup.orientation = 'landscape' } }
        # Không đọc khổ giấy: file không lưu khổ giấy thì Excel trả khổ mặc định của máy in.
        $zoom = $ps.Zoom
        if ($zoom -is [bool]) {
            $setup.fit = 'pages'
            if ($ps.FitToPagesWide -isnot [bool]) { $setup.fit_wide = [int]$ps.FitToPagesWide }
            if ($ps.FitToPagesTall -isnot [bool]) { $setup.fit_tall = [int]$ps.FitToPagesTall }
            if ($null -eq $setup.fit_wide -and $null -eq $setup.fit_tall) { $setup.fit = '' }
        } else {
            $setup.fit = 'scale'
            $setup.scale = [int]$zoom
        }
        # Chỉ lấy ngắt trang thủ công (xlPageBreakManual = -4135).
        $setup.row_breaks = @($ws.HPageBreaks | Where-Object { $_.Type -eq -4135 } | ForEach-Object { [int]$_.Location.Row } | Sort-Object -Unique)
        $setup.col_breaks = @($ws.VPageBreaks | Where-Object { $_.Type -eq -4135 } | ForEach-Object { [int]$_.Location.Column } | Sort-Object -Unique | ForEach-Object { ([string]$ws.Cells.Item(1, $_).Address($false, $false)) -replace '\d', '' })
        $result.sheets += [pscustomobject]@{ sheet = [string]$name; setup = [pscustomobject]$setup }
    }
    foreach ($ref in @($request.cells)) {
        if ($null -eq $ref) { continue }
        $sheetName = [string]$ref.sheet
        if ($names -notcontains $sheetName) {
            if ($result.missing -notcontains $sheetName) { $result.missing += $sheetName }
            continue
        }
        try {
            $cell = $book.Worksheets.Item($sheetName).Range([string]$ref.cell).Cells.Item(1, 1).MergeArea.Cells.Item(1, 1)
            $result.formats += [pscustomobject]@{ sheet = $sheetName; cell = [string]$ref.cell; format = (Get-CellFormat $cell) }
        } catch {
            $result.warnings += (T "Không đọc được định dạng ô $sheetName!$($ref.cell)." "Could not read the format of cell $sheetName!$($ref.cell).")
        }
    }
    $result.ok = $true
} catch {
    $result.error = $_.Exception.Message
} finally {
    if ($null -ne $book) { try { [void]$book.Close($false) } catch { } }
    if ($null -ne $excel) { try { [void]$excel.Quit() } catch { } }
}
$result | ConvertTo-Json -Compress -Depth 10
