$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$out=New-Object IO.MemoryStream
$w=New-Object IO.BinaryWriter($out)
$sizes=@(16,20,24,32,40,48,64,128,256)
$w.Write([uint16]0);$w.Write([uint16]1);$w.Write([uint16]$sizes.Count)
$data=New-Object IO.MemoryStream
foreach ($n in $sizes) {
  $img=[Drawing.Bitmap]::new($n,$n)
  $g=[Drawing.Graphics]::FromImage($img)
  $g.SmoothingMode=[Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.ScaleTransform([float]($n/128),[float]($n/128))
  $path=[Drawing.Drawing2D.GraphicsPath]::new()
  $path.AddArc(4,4,56,56,180,90);$path.AddArc(68,4,56,56,270,90);$path.AddArc(68,68,56,56,0,90);$path.AddArc(4,68,56,56,90,90);$path.CloseFigure()
  $brush=[Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.Rectangle]::new(0,0,128,128),[Drawing.Color]::FromArgb(20,171,150),[Drawing.Color]::FromArgb(8,68,84),[float]55)
  $g.FillPath($brush,$path)
  $pen=[Drawing.Pen]::new([Drawing.Color]::White,9)
  $pen.StartCap=$pen.EndCap=[Drawing.Drawing2D.LineCap]::Round
  $pen.LineJoin=[Drawing.Drawing2D.LineJoin]::Round
  $mouse=[Drawing.Drawing2D.GraphicsPath]::new()
  $mouse.AddArc(40,23,58,58,180,180);$mouse.AddArc(40,49,58,58,0,180);$mouse.CloseFigure()
  $g.DrawPath($pen,$mouse)
  $g.DrawLine($pen,69,42,69,56)
  $pen.Color=[Drawing.Color]::FromArgb(173,255,194)
  $g.DrawLine($pen,23,51,23,76)
  $buf=New-Object IO.MemoryStream
  $img.Save($buf,[Drawing.Imaging.ImageFormat]::Png)
  $w.Write([byte]($n%256));$w.Write([byte]($n%256));$w.Write([uint16]0);$w.Write([uint16]1);$w.Write([uint16]32)
  $w.Write([uint32]$buf.Length);$w.Write([uint32](6+16*$sizes.Count+$data.Length))
  $buf.WriteTo($data)
  foreach ($item in @($buf,$mouse,$pen,$brush,$path,$g,$img)) {$item.Dispose()}
}
$data.WriteTo($out)
[IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'SideKey.ico'),$out.ToArray())
$data.Dispose();$w.Dispose();$out.Dispose()
