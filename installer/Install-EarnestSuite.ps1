<#
.SYNOPSIS
    Installeur graphique simple pour la suite Earnest (IDE, Cockpit, BCPE KB, MCPs).
    Configure automatiquement les binaires, le PATH, la cle du coffre Chromatix et les variables d'environnement.
#>
param(
    [switch]$Silent,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Earnest"),
    [string]$VaultKey = "",
    [string]$OllamaHost = "http://127.0.0.1:11434",
    [string]$OllamaNumCtx = "131072",
    [switch]$SkipShortcuts,
    [switch]$WithWhisper
)

$ErrorActionPreference = "Stop"
$ScriptRoot = $PSScriptRoot
$BinSourceDir = Join-Path $ScriptRoot "bin"
if (-not (Test-Path $BinSourceDir)) {
    $BinSourceDir = $ScriptRoot
}

function New-RandomVaultKey {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    $rng.GetBytes($bytes)
    $rng.Dispose()
    return ([System.BitConverter]::ToString($bytes) -replace "-", "").ToLowerInvariant()
}

function Set-UserEnvVar([string]$Name, [string]$Value) {
    [Environment]::SetEnvironmentVariable($Name, $Value, "User")
    Set-Item -Path "Env:$Name" -Value $Value
}

function Add-UserPath([string]$Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    if ([string]::IsNullOrWhiteSpace($current)) {
        Set-UserEnvVar "Path" $Dir
        return
    }
    $parts = $current -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
    $exists = $parts | Where-Object { $_.TrimEnd("\") -ieq $Dir.TrimEnd("\") }
    if (-not $exists) {
        $updated = ($parts + $Dir) -join ";"
        Set-UserEnvVar "Path" $updated
    }
}

function Broadcast-EnvChange {
    try {
        Add-Type -Namespace Win32 -Name NativeMethods -MemberDefinition @"
[DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Auto)]
public static extern IntPtr SendMessageTimeout(
    IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam,
    uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
"@ -ErrorAction SilentlyContinue | Out-Null
        $res = [UIntPtr]::Zero
        [Win32.NativeMethods]::SendMessageTimeout([IntPtr]0xffff, 0x001A, [UIntPtr]::Zero, "Environment", 2, 2000, [ref]$res) | Out-Null
    } catch {}
}

function New-Shortcut([string]$ShortcutPath, [string]$TargetPath, [string]$WorkingDir, [string]$Description) {
    if (-not (Test-Path $TargetPath)) { return }
    $shell = New-Object -ComObject WScript.Shell
    $sc = $shell.CreateShortcut($ShortcutPath)
    $sc.TargetPath = $TargetPath
    $sc.WorkingDirectory = $WorkingDir
    $sc.Description = $Description
    $sc.IconLocation = "$TargetPath,0"
    $sc.Save()
}

function Invoke-EarnestInstall {
    param(
        [string]$TargetDir,
        [string]$MasterKey,
        [string]$OllamaUrl,
        [string]$NumCtx,
        [bool]$InstallIde,
        [bool]$InstallCockpit,
        [bool]$InstallKb,
        [bool]$InstallMcps,
        [bool]$ConfigurePath,
        [bool]$CreateShortcuts,
        [bool]$GenerateMcpJson,
        [bool]$InstallWhisper = $false,
        [scriptblock]$OnLog = { param($msg) Write-Host $msg }
    )

    $binDir = Join-Path $TargetDir "bin"
    $dataDir = Join-Path $TargetDir "data"
    $vaultsDir = Join-Path $env:APPDATA "Earnest\vaults"

    New-Item -ItemType Directory -Force -Path $binDir, $dataDir, $vaultsDir | Out-Null
    & $OnLog "Dossiers crees : $TargetDir"

    # Arreter proprement d'eventuels processus Earnest en cours pour debloquer le remplacement des .exe
    $procNames = @("earnest-ide-desktop", "earnest-desktop", "earnest-core", "earnest", "kb", "earnest_gov_mcp", "wf-mcp")
    $stoppedAny = $false
    foreach ($pn in $procNames) {
        $procs = Get-Process -Name $pn -ErrorAction SilentlyContinue
        foreach ($pr in $procs) {
            try {
                Stop-Process -Id $pr.Id -Force -ErrorAction Stop
                $stoppedAny = $true
                & $OnLog "Processus arrete pour mise a jour : $pn (PID $($pr.Id))"
            } catch {
                & $OnLog "[Avertissement] Impossible d'arreter $pn (PID $($pr.Id)) : $($_.Exception.Message)"
            }
        }
    }
    if ($stoppedAny) { Start-Sleep -Milliseconds 500 }

    $copied = @()
    $wanted = @()
    if ($InstallIde) {
        $wanted += "earnest-ide-desktop.exe"
        $wanted += "earnest.exe"
    }
    if ($InstallCockpit) { $wanted += "earnest-desktop.exe" }
    if ($InstallKb) { $wanted += "kb.exe" }
    if ($InstallMcps) {
        $wanted += "earnest_gov_mcp.exe"
        $wanted += "wf-mcp.exe"
    }

    foreach ($exe in $wanted) {
        $src = Join-Path $BinSourceDir $exe
        if (Test-Path $src) {
            Copy-Item -Force $src (Join-Path $binDir $exe)
            $copied += $exe
            & $OnLog "Copie : $exe"
        } else {
            & $OnLog "[Info] Binaire absent du paquet : $exe"
        }
    }

    $kbDbSrc = Join-Path $ScriptRoot "kb.db"
    $kbDbDst = Join-Path $dataDir "kb.db"
    if ((Test-Path $kbDbSrc) -and -not (Test-Path $kbDbDst)) {
        Copy-Item -Force $kbDbSrc $kbDbDst
        & $OnLog "Base de connaissances initialisee : $kbDbDst"
    }

    & $OnLog "Configuration des variables d'environnement..."
    Set-UserEnvVar "EARNEST_HOME" $TargetDir
    Set-UserEnvVar "EARNEST_VAULTS_DIR" $vaultsDir
    Set-UserEnvVar "EARNEST_KB_DB" $kbDbDst
    if (-not [string]::IsNullOrWhiteSpace($MasterKey)) {
        Set-UserEnvVar "EARNEST_VAULT_KEY" $MasterKey
        Set-UserEnvVar "SECRET_VAULT_KEY" $MasterKey
    }
    if (-not [string]::IsNullOrWhiteSpace($OllamaUrl)) {
        Set-UserEnvVar "OLLAMA_HOST" $OllamaUrl.Trim()
    }
    if (-not [string]::IsNullOrWhiteSpace($NumCtx)) {
        Set-UserEnvVar "EARNEST_OLLAMA_NUM_CTX" $NumCtx.Trim()
    }
    if ($ConfigurePath) {
        Add-UserPath $binDir
        & $OnLog "PATH utilisateur mis a jour ($binDir)"
    }
    Broadcast-EnvChange

    if ($GenerateMcpJson) {
        $mcpPath = Join-Path $TargetDir "mcp.json"
        $servers = [ordered]@{}
        if (Test-Path $mcpPath) {
            try {
                $existingMcp = Get-Content -Path $mcpPath -Raw -Encoding UTF8 | ConvertFrom-Json
                if ($existingMcp -and $existingMcp.mcpServers) {
                    foreach ($prop in $existingMcp.mcpServers.PSObject.Properties) {
                        $servers[$prop.Name] = $prop.Value
                    }
                }
            } catch {
                & $OnLog "[Avertissement] mcp.json existant illisible, regeneration propre."
            }
        }
        $servers["earnest-governance"] = @{
            command = (Join-Path $binDir "earnest_gov_mcp.exe")
            args = @()
        }
        $servers["earnest-wfl"] = @{
            command = (Join-Path $binDir "wf-mcp.exe")
            args = @()
        }
        $servers["earnest-bcpe"] = @{
            command = (Join-Path $binDir "kb.exe")
            args = @("--db", $kbDbDst, "mcp")
        }
        $mcpObj = [ordered]@{ mcpServers = $servers }
        $mcpObj | ConvertTo-Json -Depth 6 | Set-Content -Path $mcpPath -Encoding UTF8
        & $OnLog "Configuration MCP generee/mise a jour : $mcpPath"
    }

    if ($CreateShortcuts) {
        $desktop = [Environment]::GetFolderPath("Desktop")
        $startMenu = Join-Path ([Environment]::GetFolderPath("StartMenu")) "Programs\Earnest"
        New-Item -ItemType Directory -Force -Path $startMenu | Out-Null

        $ideExe = Join-Path $binDir "earnest-ide-desktop.exe"
        if (Test-Path $ideExe) {
            New-Shortcut (Join-Path $desktop "Earnest IDE.lnk") $ideExe $TargetDir "Earnest IDE Pro"
            New-Shortcut (Join-Path $startMenu "Earnest IDE.lnk") $ideExe $TargetDir "Earnest IDE Pro"
            & $OnLog "Raccourcis crees : Earnest IDE"
        }

        $cockpitExe = Join-Path $binDir "earnest-desktop.exe"
        if (Test-Path $cockpitExe) {
            New-Shortcut (Join-Path $desktop "Earnest Cockpit.lnk") $cockpitExe $TargetDir "Earnest Agent Cockpit"
            New-Shortcut (Join-Path $startMenu "Earnest Cockpit.lnk") $cockpitExe $TargetDir "Earnest Agent Cockpit"
            & $OnLog "Raccourcis crees : Earnest Cockpit"
        }
    }

    if ($InstallWhisper) {
        $whisperDir = Join-Path $env:USERPROFILE ".local\share\agent-manager\whisper"
        New-Item -ItemType Directory -Force -Path $whisperDir | Out-Null
        $driveRoot = [System.IO.Path]::GetPathRoot($whisperDir)
        $driveInfo = [System.IO.DriveInfo]::new($driveRoot)
        $freeMb = [math]::Round($driveInfo.AvailableFreeSpace / 1MB)
        if ($freeMb -lt 1500) {
            & $OnLog "[Avertissement] Espace disque insuffisant pour Whisper ($freeMb Mo libres sur $driveRoot, min 1500 Mo requis). Etape ignoree."
        } else {
            & $OnLog "Espace disque OK ($freeMb Mo libres). Preparation de Whisper..."
            $binOk = (Test-Path (Join-Path $whisperDir "whisper-server.exe")) -and (Test-Path (Join-Path $whisperDir "ggml.dll"))
            if (-not $binOk) {
                $zipWhisper = Join-Path $whisperDir "whisper-bin-x64.zip"
                & $OnLog "Telechargement des binaires Whisper (CUDA x64)..."
                curl.exe -L -f -s -S "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip" -o $zipWhisper
                if ($LASTEXITCODE -eq 0 -and (Test-Path $zipWhisper)) {
                    Expand-Archive -Path $zipWhisper -DestinationPath $whisperDir -Force
                    Remove-Item $zipWhisper -Force -ErrorAction SilentlyContinue
                    Get-ChildItem -Path $whisperDir -Recurse -Include "whisper-server.exe","whisper-cli.exe","*.dll" | ForEach-Object {
                        Move-Item $_.FullName -Destination $whisperDir -Force -ErrorAction SilentlyContinue
                    }
                    & $OnLog "Binaires Whisper installes dans : $whisperDir"
                } else {
                    & $OnLog "[Avertissement] Echec telechargement binaires Whisper (code $LASTEXITCODE)."
                }
            }
            $modelWhisper = Join-Path $whisperDir "ggml-large-v3-turbo-q5_0.bin"
            if (-not (Test-Path $modelWhisper)) {
                & $OnLog "Telechargement du modele ggml-large-v3-turbo-q5_0.bin (~574 Mo)..."
                curl.exe -L -f -s -S "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin" -o $modelWhisper
                if ($LASTEXITCODE -eq 0) {
                    & $OnLog "Modele Whisper installe : $modelWhisper"
                } else {
                    & $OnLog "[Avertissement] Echec telechargement modele Whisper (code $LASTEXITCODE)."
                }
            }
        }
    }

    & $OnLog "Installation terminee ! ($($copied.Count) binaire(s) deploye(s))"
    return $binDir
}

if ($Silent) {
    $existingSilentKey = [Environment]::GetEnvironmentVariable("EARNEST_VAULT_KEY", "User")
    $key = if (-not [string]::IsNullOrWhiteSpace($VaultKey)) {
        $VaultKey
    } elseif (-not [string]::IsNullOrWhiteSpace($existingSilentKey)) {
        $existingSilentKey
    } else {
        New-RandomVaultKey
    }
    Invoke-EarnestInstall -TargetDir $InstallDir -MasterKey $key -OllamaUrl $OllamaHost -NumCtx $OllamaNumCtx `
        -InstallIde $true -InstallCockpit $true -InstallKb $true -InstallMcps $true `
        -ConfigurePath $true -CreateShortcuts (-not $SkipShortcuts) -GenerateMcpJson $true -InstallWhisper ([bool]$WithWhisper) | Out-Null
    exit 0
}

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

# Palette Earnest IDE (#060e20 / #0b1326 / #171f33 / #8083ff / #4edea3)
$BgBase     = [System.Drawing.Color]::FromArgb(6, 14, 32)
$BgSurface  = [System.Drawing.Color]::FromArgb(11, 19, 38)
$BgCard     = [System.Drawing.Color]::FromArgb(23, 31, 51)
$FgPrimary  = [System.Drawing.Color]::FromArgb(218, 226, 253)
$FgMuted    = [System.Drawing.Color]::FromArgb(152, 156, 178)
$AccentInd  = [System.Drawing.Color]::FromArgb(128, 131, 255)
$AccentEm   = [System.Drawing.Color]::FromArgb(78, 222, 163)

$FontTitle  = New-Object System.Drawing.Font("Segoe UI", 14, [System.Drawing.FontStyle]::Bold)
$FontSub    = New-Object System.Drawing.Font("Segoe UI", 9.5)
$FontBold   = New-Object System.Drawing.Font("Segoe UI", 9.5, [System.Drawing.FontStyle]::Bold)
$FontMono   = New-Object System.Drawing.Font("Consolas", 9.5)

$form = New-Object System.Windows.Forms.Form
$form.Text = "Installation de la Suite Earnest"
$form.Size = New-Object System.Drawing.Size(640, 490)
$form.StartPosition = "CenterScreen"
$form.FormBorderStyle = "FixedDialog"
$form.MaximizeBox = $false
$form.BackColor = $BgBase
$form.ForeColor = $FgPrimary

# Header
$hdr = New-Object System.Windows.Forms.Panel
$hdr.Dock = "Top"
$hdr.Height = 72
$hdr.BackColor = $BgSurface
$form.Controls.Add($hdr)

$lblTitle = New-Object System.Windows.Forms.Label
$lblTitle.Text = "Bienvenue dans l'installeur Earnest"
$lblTitle.Font = $FontTitle
$lblTitle.ForeColor = $FgPrimary
$lblTitle.Location = New-Object System.Drawing.Point(22, 12)
$lblTitle.AutoSize = $true
$hdr.Controls.Add($lblTitle)

$lblStep = New-Object System.Windows.Forms.Label
$lblStep.Text = "Etape 1 / 4 — Choix des composants"
$lblStep.Font = $FontSub
$lblStep.ForeColor = $AccentInd
$lblStep.Location = New-Object System.Drawing.Point(24, 42)
$lblStep.AutoSize = $true
$hdr.Controls.Add($lblStep)

# Footer nav
$ftr = New-Object System.Windows.Forms.Panel
$ftr.Dock = "Bottom"
$ftr.Height = 56
$ftr.BackColor = $BgSurface
$form.Controls.Add($ftr)

$btnBack = New-Object System.Windows.Forms.Button
$btnBack.Text = "< Precedent"
$btnBack.Size = New-Object System.Drawing.Size(110, 32)
$btnBack.Location = New-Object System.Drawing.Point(290, 12)
$btnBack.FlatStyle = "Flat"
$btnBack.BackColor = $BgCard
$btnBack.ForeColor = $FgPrimary
$btnBack.Font = $FontSub
$btnBack.Enabled = $false
$ftr.Controls.Add($btnBack)

$btnNext = New-Object System.Windows.Forms.Button
$btnNext.Text = "Suivant >"
$btnNext.Size = New-Object System.Drawing.Size(120, 32)
$btnNext.Location = New-Object System.Drawing.Point(410, 12)
$btnNext.FlatStyle = "Flat"
$btnNext.BackColor = $AccentInd
$btnNext.ForeColor = [System.Drawing.Color]::White
$btnNext.Font = $FontBold
$ftr.Controls.Add($btnNext)

$btnCancel = New-Object System.Windows.Forms.Button
$btnCancel.Text = "Annuler"
$btnCancel.Size = New-Object System.Drawing.Size(80, 32)
$btnCancel.Location = New-Object System.Drawing.Point(538, 12)
$btnCancel.FlatStyle = "Flat"
$btnCancel.BackColor = $BgCard
$btnCancel.ForeColor = $FgMuted
$btnCancel.Font = $FontSub
$btnCancel.Add_Click({ $form.Close() })
$ftr.Controls.Add($btnCancel)

function New-PagePanel {
    $p = New-Object System.Windows.Forms.Panel
    $p.Location = New-Object System.Drawing.Point(20, 86)
    $p.Size = New-Object System.Drawing.Size(584, 300)
    $p.BackColor = $BgBase
    $p.Visible = $false
    $form.Controls.Add($p)
    return $p
}

# --- PAGE 1 : Composants & Dossier ---
$p1 = New-PagePanel
$p1.Visible = $true

$l1 = New-Object System.Windows.Forms.Label
$l1.Text = "Selectionnez les modules Earnest a installer sur votre ordinateur :"
$l1.Font = $FontSub; $l1.ForeColor = $FgPrimary
$l1.Location = New-Object System.Drawing.Point(4, 6); $l1.AutoSize = $true
$p1.Controls.Add($l1)

$chkIde = New-Object System.Windows.Forms.CheckBox
$chkIde.Text = "Earnest IDE Pro (Editeur de code & Agent IA)"
$chkIde.Checked = $true; $chkIde.Font = $FontBold; $chkIde.ForeColor = $FgPrimary
$chkIde.Location = New-Object System.Drawing.Point(12, 38); $chkIde.Size = New-Object System.Drawing.Size(550, 26)
$p1.Controls.Add($chkIde)

$chkCockpit = New-Object System.Windows.Forms.CheckBox
$chkCockpit.Text = "Earnest Agent Cockpit (Tour de controle agents)"
$chkCockpit.Checked = $true; $chkCockpit.Font = $FontSub; $chkCockpit.ForeColor = $FgPrimary
$chkCockpit.Location = New-Object System.Drawing.Point(12, 68); $chkCockpit.Size = New-Object System.Drawing.Size(550, 26)
$p1.Controls.Add($chkCockpit)

$chkKb = New-Object System.Windows.Forms.CheckBox
$chkKb.Text = "Serveur BCPE Knowledge Base (kb.exe)"
$chkKb.Checked = $true; $chkKb.Font = $FontSub; $chkKb.ForeColor = $FgPrimary
$chkKb.Location = New-Object System.Drawing.Point(12, 98); $chkKb.Size = New-Object System.Drawing.Size(550, 26)
$p1.Controls.Add($chkKb)

$chkMcps = New-Object System.Windows.Forms.CheckBox
$chkMcps.Text = "Serveurs MCP Gouvernance & Workflows (earnest_gov_mcp, wf-mcp)"
$chkMcps.Checked = $true; $chkMcps.Font = $FontSub; $chkMcps.ForeColor = $FgPrimary
$chkMcps.Location = New-Object System.Drawing.Point(12, 128); $chkMcps.Size = New-Object System.Drawing.Size(550, 26)
$p1.Controls.Add($chkMcps)

$lDir = New-Object System.Windows.Forms.Label
$lDir.Text = "Dossier d'installation :"
$lDir.Font = $FontBold; $lDir.ForeColor = $FgMuted
$lDir.Location = New-Object System.Drawing.Point(4, 180); $lDir.AutoSize = $true
$p1.Controls.Add($lDir)

$txtDir = New-Object System.Windows.Forms.TextBox
$txtDir.Text = $InstallDir; $txtDir.Font = $FontMono
$txtDir.BackColor = $BgCard; $txtDir.ForeColor = $FgPrimary
$txtDir.Location = New-Object System.Drawing.Point(4, 206); $txtDir.Size = New-Object System.Drawing.Size(470, 26)
$p1.Controls.Add($txtDir)

$btnBrowse = New-Object System.Windows.Forms.Button
$btnBrowse.Text = "Parcourir..."
$btnBrowse.Size = New-Object System.Drawing.Size(100, 26)
$btnBrowse.Location = New-Object System.Drawing.Point(480, 205)
$btnBrowse.FlatStyle = "Flat"; $btnBrowse.BackColor = $BgCard; $btnBrowse.ForeColor = $FgPrimary
$btnBrowse.Add_Click({
    $fbd = New-Object System.Windows.Forms.FolderBrowserDialog
    $fbd.SelectedPath = $txtDir.Text
    if ($fbd.ShowDialog() -eq "OK") { $txtDir.Text = $fbd.SelectedPath }
})
$p1.Controls.Add($btnBrowse)

# --- PAGE 2 : Cle du Coffre Chromatix ---
$p2 = New-PagePanel

$lVault = New-Object System.Windows.Forms.Label
$lVault.Text = "Configurez la cle maitre de votre coffre chiffre (Chromatix Vault)."
$lVault.Font = $FontBold; $lVault.ForeColor = $FgPrimary
$lVault.Location = New-Object System.Drawing.Point(4, 6); $lVault.AutoSize = $true
$p2.Controls.Add($lVault)

$lVaultHelp = New-Object System.Windows.Forms.Label
$lVaultHelp.Text = "Cette cle protege vos secrets et cles API dans %APPDATA%\Earnest\vaults.`nElle est enregistree uniquement dans vos variables d'environnement Windows.`nSi vous debutez, cliquez simplement sur « Generer une cle securisee »."
$lVaultHelp.Font = $FontSub; $lVaultHelp.ForeColor = $FgMuted
$lVaultHelp.Location = New-Object System.Drawing.Point(4, 34); $lVaultHelp.Size = New-Object System.Drawing.Size(570, 58)
$p2.Controls.Add($lVaultHelp)

$existingKey = [Environment]::GetEnvironmentVariable("EARNEST_VAULT_KEY", "User")
if ([string]::IsNullOrWhiteSpace($existingKey)) {
    $existingKey = [Environment]::GetEnvironmentVariable("SECRET_VAULT_KEY", "User")
}
$txtKey = New-Object System.Windows.Forms.TextBox
$txtKey.Text = if ([string]::IsNullOrWhiteSpace($existingKey)) { New-RandomVaultKey } else { $existingKey }
$txtKey.Font = $FontMono; $txtKey.UseSystemPasswordChar = $true
$txtKey.BackColor = $BgCard; $txtKey.ForeColor = $AccentEm
$txtKey.Location = New-Object System.Drawing.Point(4, 108); $txtKey.Size = New-Object System.Drawing.Size(570, 28)
$p2.Controls.Add($txtKey)

$chkShowKey = New-Object System.Windows.Forms.CheckBox
$chkShowKey.Text = "Afficher la cle"
$chkShowKey.Font = $FontSub; $chkShowKey.ForeColor = $FgMuted
$chkShowKey.Location = New-Object System.Drawing.Point(4, 144); $chkShowKey.Size = New-Object System.Drawing.Size(140, 24)
$chkShowKey.Add_CheckedChanged({ $txtKey.UseSystemPasswordChar = -not $chkShowKey.Checked })
$p2.Controls.Add($chkShowKey)

$btnGenKey = New-Object System.Windows.Forms.Button
$btnGenKey.Text = "Generer une cle securisee"
$btnGenKey.Size = New-Object System.Drawing.Size(195, 30)
$btnGenKey.Location = New-Object System.Drawing.Point(4, 180)
$btnGenKey.FlatStyle = "Flat"; $btnGenKey.BackColor = $BgCard; $btnGenKey.ForeColor = $AccentEm; $btnGenKey.Font = $FontBold
$btnGenKey.Add_Click({ $txtKey.Text = New-RandomVaultKey })
$p2.Controls.Add($btnGenKey)

$btnCopyKey = New-Object System.Windows.Forms.Button
$btnCopyKey.Text = "Copier dans le presse-papier"
$btnCopyKey.Size = New-Object System.Drawing.Size(200, 30)
$btnCopyKey.Location = New-Object System.Drawing.Point(210, 180)
$btnCopyKey.FlatStyle = "Flat"; $btnCopyKey.BackColor = $BgCard; $btnCopyKey.ForeColor = $FgPrimary; $btnCopyKey.Font = $FontSub
$btnCopyKey.Add_Click({
    if (-not [string]::IsNullOrWhiteSpace($txtKey.Text)) {
        [System.Windows.Forms.Clipboard]::SetText($txtKey.Text)
        [System.Windows.Forms.MessageBox]::Show("Cle copiee ! Conservez-la en lieu sur.", "Earnest Vault") | Out-Null
    }
})
$p2.Controls.Add($btnCopyKey)

# --- PAGE 3 : IA & Environnement ---
$p3 = New-PagePanel

$lOllama = New-Object System.Windows.Forms.Label
$lOllama.Text = "Serveur Ollama (OLLAMA_HOST) :"
$lOllama.Font = $FontBold; $lOllama.ForeColor = $FgPrimary
$lOllama.Location = New-Object System.Drawing.Point(4, 10); $lOllama.AutoSize = $true
$p3.Controls.Add($lOllama)

$existingOllama = [Environment]::GetEnvironmentVariable("OLLAMA_HOST", "User")
$txtOllama = New-Object System.Windows.Forms.TextBox
$txtOllama.Text = if ([string]::IsNullOrWhiteSpace($existingOllama)) { $OllamaHost } else { $existingOllama }
$txtOllama.Font = $FontMono; $txtOllama.BackColor = $BgCard; $txtOllama.ForeColor = $FgPrimary
$txtOllama.Location = New-Object System.Drawing.Point(4, 34); $txtOllama.Size = New-Object System.Drawing.Size(370, 26)
$p3.Controls.Add($txtOllama)

$lCtx = New-Object System.Windows.Forms.Label
$lCtx.Text = "Contexte Ollama (tokens) :"
$lCtx.Font = $FontBold; $lCtx.ForeColor = $FgPrimary
$lCtx.Location = New-Object System.Drawing.Point(390, 10); $lCtx.AutoSize = $true
$p3.Controls.Add($lCtx)

$cmbCtx = New-Object System.Windows.Forms.ComboBox
$cmbCtx.DropDownStyle = "DropDownList"
$cmbCtx.Items.AddRange(@("32768", "65536", "131072", "262144"))
$cmbCtx.SelectedItem = "131072"
$cmbCtx.Font = $FontMono; $cmbCtx.BackColor = $BgCard; $cmbCtx.ForeColor = $FgPrimary
$cmbCtx.Location = New-Object System.Drawing.Point(390, 34); $cmbCtx.Size = New-Object System.Drawing.Size(180, 26)
$p3.Controls.Add($cmbCtx)

$chkPath = New-Object System.Windows.Forms.CheckBox
$chkPath.Text = "Ajouter les binaires Earnest au PATH utilisateur (recommande)"
$chkPath.Checked = $true; $chkPath.Font = $FontSub; $chkPath.ForeColor = $FgPrimary
$chkPath.Location = New-Object System.Drawing.Point(4, 86); $chkPath.Size = New-Object System.Drawing.Size(550, 26)
$p3.Controls.Add($chkPath)

$chkShortcuts = New-Object System.Windows.Forms.CheckBox
$chkShortcuts.Text = "Creer les raccourcis sur le Bureau et dans le Menu Demarrer"
$chkShortcuts.Checked = $true; $chkShortcuts.Font = $FontSub; $chkShortcuts.ForeColor = $FgPrimary
$chkShortcuts.Location = New-Object System.Drawing.Point(4, 118); $chkShortcuts.Size = New-Object System.Drawing.Size(550, 26)
$p3.Controls.Add($chkShortcuts)

$chkMcpJson = New-Object System.Windows.Forms.CheckBox
$chkMcpJson.Text = "Generer le fichier mcp.json pre-configure pour les outils IA"
$chkMcpJson.Checked = $true; $chkMcpJson.Font = $FontSub; $chkMcpJson.ForeColor = $FgPrimary
$chkMcpJson.Location = New-Object System.Drawing.Point(4, 150); $chkMcpJson.Size = New-Object System.Drawing.Size(550, 26)
$p3.Controls.Add($chkMcpJson)

$whisperDrive = [System.IO.Path]::GetPathRoot((Join-Path $env:USERPROFILE ".local"))
$whisperFreeGb = [math]::Round(([System.IO.DriveInfo]::new($whisperDrive).AvailableFreeSpace / 1GB), 1)
$chkWhisper = New-Object System.Windows.Forms.CheckBox
$chkWhisper.Text = "Installer Whisper local + modele large-v3-turbo (~650 Mo, transcription audio/video sans LLM)"
$chkWhisper.Checked = ($whisperFreeGb -ge 2.0); $chkWhisper.Font = $FontSub; $chkWhisper.ForeColor = $FgPrimary
$chkWhisper.Location = New-Object System.Drawing.Point(4, 182); $chkWhisper.Size = New-Object System.Drawing.Size(570, 26)
$p3.Controls.Add($chkWhisper)

$lWhisperSpace = New-Object System.Windows.Forms.Label
$lWhisperSpace.Text = "Espace libre sur $whisperDrive : $whisperFreeGb Go (1.5 Go min. requis pour Whisper + modele)"
$lWhisperSpace.Font = $FontSub
$lWhisperSpace.ForeColor = if ($whisperFreeGb -ge 1.5) { $FgAccent } else { [System.Drawing.Color]::FromArgb(248, 113, 113) }
$lWhisperSpace.Location = New-Object System.Drawing.Point(24, 208); $lWhisperSpace.AutoSize = $true
$p3.Controls.Add($lWhisperSpace)

# --- PAGE 4 : Installation & Log ---
$p4 = New-PagePanel

$prog = New-Object System.Windows.Forms.ProgressBar
$prog.Location = New-Object System.Drawing.Point(4, 10)
$prog.Size = New-Object System.Drawing.Size(572, 20)
$prog.Style = "Continuous"
$p4.Controls.Add($prog)

$txtLog = New-Object System.Windows.Forms.TextBox
$txtLog.Multiline = $true; $txtLog.ReadOnly = $true; $txtLog.ScrollBars = "Vertical"
$txtLog.Font = $FontMono; $txtLog.BackColor = $BgSurface; $txtLog.ForeColor = $AccentEm
$txtLog.Location = New-Object System.Drawing.Point(4, 42); $txtLog.Size = New-Object System.Drawing.Size(572, 206)
$p4.Controls.Add($txtLog)

$chkLaunch = New-Object System.Windows.Forms.CheckBox
$chkLaunch.Text = "Lancer Earnest IDE maintenant"
$chkLaunch.Checked = $true; $chkLaunch.Visible = $false
$chkLaunch.Font = $FontBold; $chkLaunch.ForeColor = $FgPrimary
$chkLaunch.Location = New-Object System.Drawing.Point(4, 258); $chkLaunch.Size = New-Object System.Drawing.Size(300, 26)
$p4.Controls.Add($chkLaunch)

$script:step = 1
$script:installedBinDir = ""
$script:finished = $false

function Update-WizardPage {
    $p1.Visible = ($script:step -eq 1)
    $p2.Visible = ($script:step -eq 2)
    $p3.Visible = ($script:step -eq 3)
    $p4.Visible = ($script:step -eq 4)
    $btnBack.Enabled = ($script:step -gt 1 -and -not $script:finished)
    switch ($script:step) {
        1 { $lblStep.Text = "Etape 1 / 4 — Choix des composants"; $btnNext.Text = "Suivant >" }
        2 { $lblStep.Text = "Etape 2 / 4 — Cle du coffre Chromatix"; $btnNext.Text = "Suivant >" }
        3 { $lblStep.Text = "Etape 3 / 4 — Configuration IA & Environnement"; $btnNext.Text = "Installer" }
        4 { $lblStep.Text = "Etape 4 / 4 — Installation"; $btnNext.Text = "Terminer" }
    }
}

$btnBack.Add_Click({
    if ($script:step -gt 1) {
        $script:step--
        Update-WizardPage
    }
})

$btnNext.Add_Click({
    if ($script:step -eq 2 -and [string]::IsNullOrWhiteSpace($txtKey.Text)) {
        [System.Windows.Forms.MessageBox]::Show("Veuillez saisir ou generer une cle pour le coffre.", "Cle requise") | Out-Null
        return
    }
    if ($script:step -lt 3) {
        $script:step++
        Update-WizardPage
        return
    }
    if ($script:step -eq 3) {
        $script:step = 4
        Update-WizardPage
        $btnBack.Enabled = $false
        $btnNext.Enabled = $false
        $prog.Value = 15
        [System.Windows.Forms.Application]::DoEvents()

        try {
            $script:installedBinDir = Invoke-EarnestInstall `
                -TargetDir $txtDir.Text.Trim() `
                -MasterKey $txtKey.Text.Trim() `
                -OllamaUrl $txtOllama.Text.Trim() `
                -NumCtx $cmbCtx.SelectedItem.ToString() `
                -InstallIde $chkIde.Checked `
                -InstallCockpit $chkCockpit.Checked `
                -InstallKb $chkKb.Checked `
                -InstallMcps $chkMcps.Checked `
                -ConfigurePath $chkPath.Checked `
                -CreateShortcuts $chkShortcuts.Checked `
                -GenerateMcpJson $chkMcpJson.Checked `
                -InstallWhisper $chkWhisper.Checked `
                -OnLog {
                    param($msg)
                    $txtLog.AppendText("$msg`r`n")
                    if ($prog.Value -lt 95) { $prog.Value += 8 }
                    [System.Windows.Forms.Application]::DoEvents()
                }
            $prog.Value = 100
            $script:finished = $true
            $btnCancel.Visible = $false
            $btnNext.Enabled = $true
            $idePath = Join-Path $script:installedBinDir "earnest-ide-desktop.exe"
            $chkLaunch.Visible = (Test-Path $idePath)
        } catch {
            $txtLog.AppendText("ERREUR : $($_.Exception.Message)`r`n")
            $btnBack.Enabled = $true
            $btnNext.Enabled = $true
        }
        return
    }
    if ($script:step -eq 4 -and $script:finished) {
        if ($chkLaunch.Visible -and $chkLaunch.Checked) {
            $idePath = Join-Path $script:installedBinDir "earnest-ide-desktop.exe"
            if (Test-Path $idePath) {
                Start-Process -FilePath $idePath -WorkingDirectory $txtDir.Text.Trim()
            }
        }
        $form.Close()
    }
})

[void]$form.ShowDialog()
