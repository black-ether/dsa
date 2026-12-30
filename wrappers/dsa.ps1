# Thin PowerShell wrapper for the dsa binary.
# Dot-source this file: the wrapper only manages session index variables.
# All traversal, filtering and rendering logic lives in the binary.

if ($PSCommandPath) {
    $global:_dsa_wrapper_dir = Split-Path -Parent $PSCommandPath
}

function global:_dsa_binary {
    $dir = $global:_dsa_wrapper_dir
    if ($dir) {
        foreach ($name in @('dsa.exe', 'dsa')) {
            $candidate = Join-Path $dir $name
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                return $candidate
            }
        }
    }
    foreach ($name in @('dsa.exe', 'dsa')) {
        $cmd = Get-Command -Name $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($cmd) {
            return $cmd.Source
        }
    }
    return $null
}

function global:_dsa_has_index_flag {
    param([object[]]$Items)
    $literal = $false
    $skip = $false
    foreach ($arg in $Items) {
        if ($literal) { continue }
        if ($skip) { $skip = $false; continue }
        $s = [string]$arg
        if ($s -eq '--') { $literal = $true; continue }
        if ($s -eq '-i' -or $s -eq '--index') { return $true }
        if (@('-l', '--depth', '-sp', '--sort', '-xf', '--exclude-file', '-xd', '--exclude-dir', '-xdr', '--exclude-dir-regex', '-is', '--isolate', '-mf', '--match-file', '-mfd', '--match-folder', '--out') -contains $s) {
            $skip = $true
        }
    }
    return $false
}

function global:dsa {
    $bin = _dsa_binary
    if (-not $bin) {
        [Console]::Error.WriteLine('dsa: binary not found beside wrapper or on PATH')
        $global:LASTEXITCODE = 127
        return
    }
    $allArgs = @($args)
    if (-not (_dsa_has_index_flag -Items $allArgs)) {
        & $bin @allArgs
        $code = $LASTEXITCODE
        $global:LASTEXITCODE = $code
        return
    }
    $oldCount = 0
    $oldVar = Get-Variable -Name '_asd_index_var_count' -Scope Global -ValueOnly -ErrorAction SilentlyContinue
    if ($null -ne $oldVar) {
        $parsedOld = 0
        if ([int]::TryParse([string]$oldVar, [ref]$parsedOld) -and $parsedOld -ge 0) {
            $oldCount = $parsedOld
        }
    }
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("dsa-index-" + [guid]::NewGuid().ToString('N') + ".ps1")
    $invoke = @("--index-vars-file=$tmp", "--shell=powershell") + $allArgs
    & $bin @invoke
    $code = $LASTEXITCODE
    if ($code -eq 0 -and (Test-Path -LiteralPath $tmp -PathType Leaf)) {
        try {
            . $tmp
            $newVar = Get-Variable -Name '_asd_index_var_count' -Scope Global -ValueOnly -ErrorAction SilentlyContinue
            $newCount = 0
            if ($null -ne $newVar) {
                $parsedNew = 0
                if ([int]::TryParse([string]$newVar, [ref]$parsedNew) -and $parsedNew -ge 0) {
                    $newCount = $parsedNew
                }
            }
            for ($i = $newCount + 1; $i -le $oldCount; $i++) {
                Remove-Variable -Name ("a$i") -Scope Global -ErrorAction SilentlyContinue
            }
        } catch {
            [Console]::Error.WriteLine("dsa: failed to load index variables: $_")
            Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
            $global:LASTEXITCODE = 1
            return
        }
    }
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    $global:LASTEXITCODE = $code
}
