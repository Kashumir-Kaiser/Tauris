#Requires -Version 5.1
# Display setup choices and the short-lived code without using console history,
# temporary files, command line arguments or a background helper service.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::EnableVisualStyles()

function Add-SetupControl($Form, $Control, $Text, $X, $Y, $Width, $Height) {
    $Control.Text = $Text
    $Control.SetBounds($X, $Y, $Width, $Height)
    $Form.Controls.Add($Control)
}

function New-SetupWindow($Request) {
    $form = New-Object Windows.Forms.Form
    $form.Text = 'Tauris Cloud'
    $form.StartPosition = 'CenterScreen'
    $form.FormBorderStyle = 'FixedDialog'
    $form.MaximizeBox = $false
    $form.AutoScaleMode = 'Dpi'
    $form.AutoScaleDimensions = [Drawing.SizeF]::new(96,96)
    $form.Font = [Drawing.Font]::new('Segoe UI',10)
    $form.BackColor = [Drawing.Color]::White
    $form.ClientSize = [Drawing.Size]::new(730,166)
    $button = New-Object Windows.Forms.Button
    $button.DialogResult = 'OK'

    if ($Request.accounts) {
        Add-SetupControl $form (New-Object Windows.Forms.Label) 'Which Cloudflare account should host Tauris?' 22 20 680 26
        $list = New-Object Windows.Forms.ComboBox
        $list.Name = 'Account'
        $list.DropDownStyle = 'DropDownList'
        foreach ($account in $Request.accounts) {
            [void]$list.Items.Add(('{0}   ({1})' -f $account.name, $account.id))
        }
        Add-SetupControl $form $list '' 22 54 680 34
        Add-SetupControl $form $button 'Continue' 576 108 126 36
        $button.Enabled = $false
        $list.add_SelectedIndexChanged({ $this.FindForm().AcceptButton.Enabled = $this.SelectedIndex -ge 0 })
        $form.AcceptButton = $button
        return $form
    }

    if ($Request.url -cnotmatch '^https://[a-z0-9-]+\.[a-z0-9-]+\.workers\.dev/mcp$' -or
        $Request.code -cnotmatch '^tc-[0-9a-f]{24}$') { throw 'Invalid connection details.' }
    $form.ClientSize = [Drawing.Size]::new(730,368)
    $heading = New-Object Windows.Forms.Label
    $heading.Font = [Drawing.Font]::new('Segoe UI',14,[Drawing.FontStyle]::Bold)
    Add-SetupControl $form $heading 'One ChatGPT connection, even when your PC is off' 22 16 686 36
    Add-SetupControl $form (New-Object Windows.Forms.Label) '1. In ChatGPT Plugins, choose + and Add custom MCP server. Name it Tauris Cloud.' 22 66 686 28
    Add-SetupControl $form (New-Object Windows.Forms.Label) '2. Paste this HTTPS URL and choose OAuth with automatic registration. Skip Tunnel.' 22 99 686 28
    $server = New-Object Windows.Forms.TextBox
    $server.Name = 'Server'
    $server.ReadOnly = $true
    Add-SetupControl $form $server $Request.url 24 134 552 28
    $copy = New-Object Windows.Forms.Button
    Add-SetupControl $form $copy 'Copy URL' 586 129 120 36
    $copy.add_Click({ $this.FindForm().Controls['Server'].SelectAll(); $this.FindForm().Controls['Server'].Copy() })

    Add-SetupControl $form (New-Object Windows.Forms.Label) '3. Enter this code only on the Tauris consent page at the hostname above. Never send it in chat.' 22 183 690 44
    $secret = New-Object Windows.Forms.TextBox
    $secret.Name = 'Code'
    $secret.ReadOnly = $true
    $secret.UseSystemPasswordChar = $true
    Add-SetupControl $form $secret $Request.code 24 231 314 28
    $show = New-Object Windows.Forms.CheckBox
    Add-SetupControl $form $show 'Show code' 352 230 112 28
    $show.add_CheckedChanged({ $this.FindForm().Controls['Code'].UseSystemPasswordChar = !$this.Checked })
    $copyCode = New-Object Windows.Forms.Button
    Add-SetupControl $form $copyCode 'Copy code' 586 226 120 36
    $copyCode.add_Click({
        try { [Windows.Forms.Clipboard]::SetText($this.FindForm().Controls['Code'].Text) }
        catch { [void][Windows.Forms.MessageBox]::Show('Clipboard busy. Select Show code to read it.') }
    })
    Add-SetupControl $form (New-Object Windows.Forms.Label) 'The code expires in 20 minutes. Once connected, close setup. Cloudflare keeps running.' 22 272 686 32
    $open = New-Object Windows.Forms.Button
    Add-SetupControl $form $open 'Open ChatGPT Plugins' 24 314 206 36
    $open.add_Click({ Start-Process 'https://chatgpt.com/plugins' -ErrorAction SilentlyContinue })
    Add-SetupControl $form $button 'Close setup' 576 314 130 36
    $form.CancelButton = $button
    return $form
}

if ($MyInvocation.InvocationName -ne '.') {
    $reader = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)
    try { $request = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
    $window = New-SetupWindow $request
    try {
        if (!$request.accounts) { Start-Process 'https://chatgpt.com/plugins' -ErrorAction SilentlyContinue }
        $choice = $window.ShowDialog()
        if ($request.accounts -and $choice -eq 'OK') {
            [Console]::Out.Write($window.Controls['Account'].SelectedIndex + 1)
        }
    } finally { $window.Dispose() }
}
