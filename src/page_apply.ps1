# Dùng chung cho excel.ps1 và page_setup.ps1 (Rust ghép vào đầu script).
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
