$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
# Đọc thiết lập trang của các worksheet từ một bản sao workbook (chỉ đọc, không lưu).
$result = @{ ok = $false; sheets = @(); missing = @(); warnings = @(); error = '' }
$excel = $null
$book = $null
$script:english = $false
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
    $book = $excel.Workbooks.Open([string]$request.path, 0, $true)
    $names = @($book.Worksheets | ForEach-Object { [string]$_.Name })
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
    $result.ok = $true
} catch {
    $result.error = $_.Exception.Message
} finally {
    if ($null -ne $book) { try { [void]$book.Close($false) } catch { } }
    if ($null -ne $excel) { try { [void]$excel.Quit() } catch { } }
}
$result | ConvertTo-Json -Compress -Depth 10
