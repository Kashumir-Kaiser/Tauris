#Requires -Version 5.1
# Only needed for choosing among multiple Cloudflare accounts.
# The one-time pairing code never passes through this process.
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

    if (!$Request.accounts) { throw 'No Cloudflare accounts supplied.' }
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

if ($MyInvocation.InvocationName -ne '.') {
    $reader = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)
    try { $request = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
    $window = New-SetupWindow $request
    try {
        $choice = $window.ShowDialog()
        if ($choice -eq 'OK') {
            [Console]::Out.Write($window.Controls['Account'].SelectedIndex + 1)
        }
    } finally { $window.Dispose() }
}
