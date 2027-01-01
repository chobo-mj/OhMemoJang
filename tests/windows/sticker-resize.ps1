# Run with pwsh -File tests/windows/sticker-resize.ps1 from the project root.
# Drives only the fixture's own HWND, without moving the user's pointer.
$ErrorActionPreference = "Stop"
if (!(Test-Path 'src/guide_stage.rs')) { throw 'Run this from the OhMemoJang root.' }
cargo build --locked
if ($LASTEXITCODE) { throw 'Build failed' }
$fixture = Join-Path $PWD "target\resize-test-$([Guid]::NewGuid())"
$env:OHMEMO_STAGE = Join-Path $fixture 'OhMemoJang\data'
$env:OHMEMO_STAGE_MODE = 'resize'
cargo test --locked guide_stage::guide_stage -- --ignored --exact
if ($LASTEXITCODE -or !(Test-Path "$env:OHMEMO_STAGE\data.db")) { throw 'No fixture data' }

Add-Type -TypeDefinition @'
using System;
using System.Threading;
using System.Runtime.InteropServices;
public class Probe {
    const string D="user32.dll";
    public delegate bool Each(IntPtr h, IntPtr l);
    [DllImport(D)] static extern bool EnumWindows(Each cb, IntPtr l);
    [DllImport(D)] static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
    [DllImport(D)] static extern bool IsWindowVisible(IntPtr h);
    [DllImport(D, CharSet=CharSet.Unicode)] static extern IntPtr GetProp(IntPtr h,string name);
    [DllImport(D)] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [DllImport(D)] static extern int GetSystemMetrics(int n);
    [DllImport(D)] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport(D)] static extern bool GetWindowRect(IntPtr h,out Rect r);
    [DllImport(D)] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport(D)] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint m,IntPtr w,IntPtr l,uint flags,uint wait,out IntPtr res);
    public struct Rect { public int x,y,r,b; public override string ToString(){return x+","+y+".."+r+","+b;} }
    static IntPtr h;
    static Rect Read(){Rect r;if(!GetWindowRect(h,out r))throw new Exception("gone");return r;}
    static int Msg(uint m,int w,int x,int y) {
        IntPtr res;
        if(SendMessageTimeoutW(h,m,(IntPtr)w,(IntPtr)((x&65535)|(y<<16)),2,3000,out res)==IntPtr.Zero) throw new Exception("window timeout");
        return (int)res;
    }
    public static void Run(int pid) {
        SetThreadDpiAwarenessContext((IntPtr)(-4));
        for(int n=0;n<90&&h==IntPtr.Zero;n++){
            Thread.Sleep(120);
            EnumWindows((a,b)=>{uint id;GetWindowThreadProcessId(a,out id);
                if(id==pid && IsWindowVisible(a) && (int)GetProp(a,"OhMemoJang.StickerEdges")>0) h=a;
                return true;}, IntPtr.Zero);
        }
        if(h==IntPtr.Zero)throw new Exception("No fixture sticker");
        Thread.Sleep(400);
        Console.WriteLine("DPI="+GetDpiForWindow(h)+" physical height="+GetSystemMetrics(1));
        foreach(int edge in new[]{10,12,15,13,17}){
            Rect start=Read();
            int x=edge==10||edge==13?start.x+3:edge==17?start.r-4:(start.x+start.r)/2;
            int y=edge==12||edge==13?start.y+3:edge==15||edge==17?start.b-4:(start.y+start.b)/2;
            if(Msg(0x84,0,x,y)!=edge)throw new Exception("hit "+edge);
            Msg(0xa1,edge,x,y);
            for(int j=0;j<=40;j++){
                Rect a=Read();
                int px=j==40?x:edge==10||edge==13?x-100+j%6*12:edge==17?x+70-j%7*6:x;
                int py=j==40?y:edge==12||edge==13?j%4*5:edge==15||edge==17?GetSystemMetrics(1)-1-j%4*5:y;
                Msg(j==40?0x202u:0x200u,j==40?0:1,px-a.x,py-a.y);
                Rect r=Read(), c;GetClientRect(h,out c);
                if(r.x!=start.x+(edge==10||edge==13?px-x:0)||r.r!=start.r+(edge==17?px-x:0)
                  ||r.y!=start.y+(edge==12||edge==13?py-y:0)||r.b!=start.b+(edge==15||edge==17?py-y:0)
                  ||r.r-r.x!=c.r||r.b-r.y!=c.b||!IsWindowVisible(h))
                    throw new Exception("edge="+edge+" step="+j+" start="+start+" cursor="+px+","+py+" got="+r+" client="+c);
            }
            Console.WriteLine("edge "+edge+" 41/41 OK "+Read());
        }
        // Alternate direction on every message without sleeping, including
        // odd widths and both corners. Sample the anchored edge after each
        // presentation, and check it again after the last repaint.
        foreach(int edge in new[]{10,13,16}){
            Rect start=Read();
            int x=start.x+3, y=edge==13?start.y+3:edge==16?start.b-4:(start.y+start.b)/2;
            if(Msg(0x84,0,x,y)!=edge)throw new Exception("hit "+edge);
            Msg(0xa1,edge,x,y);
            for(int j=0;j<=100;j++){
                int dx=j==100?0:(j%2==0?-111+j%17:-1-j%13);
                int dy=j==100||edge==10?0:(edge==13?-1:1)*(j%11);
                Rect a=Read();
                Msg(j==100?0x202u:0x200u,j==100?0:1,x+dx-a.x,y+dy-a.y);
                Rect r=Read(), c;
                if(!GetClientRect(h,out c)||r.r!=start.r||r.x!=start.x+dx||c.r!=r.r-r.x
                  ||r.y!=start.y+(edge==13?dy:0)||r.b!=start.b+(edge==16?dy:0)||!IsWindowVisible(h))
                    throw new Exception("rapid edge="+edge+" step="+j+" start="+start+" got="+r+" client="+c);
            }
            Thread.Sleep(120);
            if(!Read().Equals(start))throw new Exception("late resize "+edge);
            Console.WriteLine("rapid edge "+edge+" 101/101 OK "+Read());
        }
        var s=Read(); Msg(0xa1,10,s.x+2,s.y+100);Msg(0x200,1,-50,100);Msg(0x100,27,0,0);
        if(!Read().Equals(s))throw new Exception("Escape");
        Msg(0xa1,10,s.x+2,s.y+100);Msg(0x1f,0,0,0);Msg(0x200,0,50,100);
        if(!Read().Equals(s))throw new Exception("Cancel");
        Console.WriteLine("Escape and cancel OK");
    }
}
'@

$start = [System.Diagnostics.ProcessStartInfo]::new()
$start.FileName = (Resolve-Path "target\debug\ohmemojang.exe").Path
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.Environment['OHMEMOJANG_SANDBOX'] = '1'
$start.Environment['APPDATA'] = $fixture
$start.Environment['LOCALAPPDATA'] = $fixture
$p = [System.Diagnostics.Process]::Start($start)
try {
    [Probe]::Run($p.Id)
} finally {
    if (!$p.HasExited) {
        $p.Kill()
        $p.WaitForExit()
    }
    $p.Dispose()
}
