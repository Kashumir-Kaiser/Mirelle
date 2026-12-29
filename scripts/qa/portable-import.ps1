# Run from repository root on a disposable Windows desktop with no Mirelle running.
# The test keeps both output files in a new profile subdirectory for inspection.
param([Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Diagnostics;
using System.Threading;
using System.Runtime.InteropServices;
public static class Smoke {
 const string U="user32.dll";
 delegate bool Callback(IntPtr h,IntPtr arg);
 [DllImport(U)] static extern bool EnumWindows(Callback fn, IntPtr arg);
 [DllImport(U)] static extern bool EnumChildWindows(IntPtr w,Callback fn,IntPtr arg);
 [DllImport(U)] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
 [DllImport(U)] static extern int GetDlgCtrlID(IntPtr h);
 [DllImport(U)] static extern bool IsWindowVisible(IntPtr h);
 [DllImport(U)] static extern bool IsWindowEnabled(IntPtr h);
 [DllImport(U,CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder s,int n);
 [DllImport(U,CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,int m,int w,StringBuilder b);
 [DllImport(U,CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,int m,int w,string s);
 [DllImport(U)] static extern bool PostMessage(IntPtr h,int m,int w,int l);
 static Process app;
 static string Class(IntPtr h){var b=new StringBuilder(256);GetClassName(h,b,256);return b.ToString();}
 static string Title(IntPtr h){var b=new StringBuilder(512);SendMessage(h,13,512,b);return b.ToString();}
 static IntPtr Find(IntPtr parent,string cls,int id,bool dump){
  IntPtr result=IntPtr.Zero;
  Callback cb=delegate(IntPtr h,IntPtr p){
   int pid;GetWindowThreadProcessId(h,out pid);
   if(pid!=app.Id||!IsWindowVisible(h))return true;
   if(dump){Console.WriteLine("{0} {1} {2}",Class(h),GetDlgCtrlID(h),Title(h));if(parent==IntPtr.Zero)Find(h,"",0,true);return true;}
   if((cls==""||Class(h)==cls)&&(id==0||GetDlgCtrlID(h)==id)&&IsWindowEnabled(h)){result=h;return false;}return true;
  };
  if(parent==IntPtr.Zero)EnumWindows(cb,IntPtr.Zero);else EnumChildWindows(parent,cb,IntPtr.Zero);
  return result;
 }
 static IntPtr Wait(IntPtr parent,string cls,int id){
  for(int i=0;i<160;i++){
   if(app.HasExited)throw new Exception("App exited "+app.ExitCode);
   var h=Find(parent,cls,id,false);if(h!=IntPtr.Zero)return h;Thread.Sleep(100);
  }
  Find(IntPtr.Zero,"",0,true);throw new Exception("Missing "+cls+" "+id);
 }
 static void Click(int id){var panel=Wait(IntPtr.Zero,"Mirelle.Paper.v1",0);var h=Wait(panel,"",id);Console.WriteLine("Click "+Title(h));PostMessage(h,245,0,0);Thread.Sleep(600);}
 static string Saved(){var panel=Wait(IntPtr.Zero,"Mirelle.Paper.v1",0); Wait(panel,"",138);string path=Title(Wait(panel,"",153)); Console.WriteLine("OUTPUT "+path);Click(138);return path;}
 static void Dialog(string path){
  var d=Wait(IntPtr.Zero,"#32770",0);Thread.Sleep(500);Console.WriteLine(Title(d));
  var control=Find(d,"",1148,false);var field=control==IntPtr.Zero?Wait(d,"Edit",1001):Wait(control,"Edit",0);
  SendMessage(field,12,0,path);Thread.Sleep(250);
  if(Title(field)!=path)throw new Exception("Wrong filename");
  PostMessage(Wait(d,"",1),245,0,0);Thread.Sleep(1700);
 }
 public static void Run(string exe,string first,string second,string output){
  app=Process.Start(new ProcessStartInfo(exe){WorkingDirectory=System.IO.Path.GetDirectoryName(exe),UseShellExecute=false});
  var reader=Wait(IntPtr.Zero,"Mirelle.Archivist.v1",0);
  try{
   PostMessage(reader,514,0,0);Dialog(first);Find(IntPtr.Zero,"",0,true);
   Click(113);Dialog(second);Click(114);Click(105);Dialog(output);
   if(!String.Equals(output,Saved(),StringComparison.OrdinalIgnoreCase))throw new Exception("Unexpected PDF destination");
   if(!System.IO.File.Exists(output))throw new Exception("Missing saved document");
   Console.WriteLine("MERGED "+new System.IO.FileInfo(output).Length);
   var folder=System.IO.Path.GetDirectoryName(output);
   PostMessage(reader,514,0,0);Dialog(System.IO.Path.Combine(folder,"ramp.png"));Find(IntPtr.Zero,"",0,true);
   Click(118);Click(105);Dialog(System.IO.Path.Combine(folder,"ramp-optimized.png"));
   Click(140);var png=Saved();
   Console.WriteLine("OPTIMIZED "+new System.IO.FileInfo(png).Length);
  }finally{PostMessage(reader,16,0,0);app.WaitForExit(3000);}
 }
}
'@
$manifest=Get-Content tests/fixtures/reference/manifest.json -Raw | ConvertFrom-Json
foreach ($name in 'cover.pdf','report.pdf','ramp.png') {
    if ((Get-FileHash "tests/fixtures/reference/$name").Hash -ne $manifest.files.$name.sha256) {throw "Fixture mismatch $name"}
}
$base=Join-Path $env:USERPROFILE 'Mirelle test'
New-Item -ItemType Directory $base | Out-Null
Copy-Item tests/fixtures/reference/cover.pdf "$base/Group Presentation (1).pdf"
Copy-Item tests/fixtures/reference/report.pdf "$base/Second.pdf"
Copy-Item tests/fixtures/reference/ramp.png "$base/ramp.png"
Expand-Archive -LiteralPath $Zip -DestinationPath "$base/app"
$exe=(Get-ChildItem "$base/app" -Recurse -Filter Mirelle.exe).FullName
[Smoke]::Run($exe,"$base\Group Presentation (1).pdf","$base\Second.pdf","$base\packet.pdf")
$pages = & (Join-Path (Split-Path $exe) qpdf.exe) --show-npages "$base/packet.pdf"
if ($LASTEXITCODE -or $pages -ne 7) {throw "qpdf verification failed"}
foreach ($name in 'cover.pdf','report.pdf','ramp.png') {
    $copy = @{'cover.pdf'='Group Presentation (1).pdf';'report.pdf'='Second.pdf';'ramp.png'='ramp.png'}[$name]
    if ((Get-FileHash "$base/$copy").Hash -ne $manifest.files.$name.sha256) {throw "Original changed $name"}
}
if ((Get-FileHash "$base/ramp-optimized.png").Hash -ne '89e99cfd63cdad356f40150191e09c0afcc92712163a044c1ef992149ad43f4c') {throw "PNG differs from pixel-verified result"}
