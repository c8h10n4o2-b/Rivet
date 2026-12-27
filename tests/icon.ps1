# SPDX-License-Identifier: MPL-2.0
# Inspect the linked executable without starting it or touching Rivet settings.
param([Parameter(Mandatory)][string]$Exe, [string]$Preview)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
if(!('RivetIcon' -as [type])) {
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class RivetIcon {
    [DllImport("kernel32", CharSet=CharSet.Unicode)] public static extern IntPtr LoadLibraryEx(string file,IntPtr reserved,int flags);
    [DllImport("kernel32")] public static extern bool FreeLibrary(IntPtr mod);
    [DllImport("kernel32")] static extern IntPtr FindResourceW(IntPtr mod,IntPtr id,IntPtr type);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr mod,IntPtr res);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr data);
    [DllImport("kernel32")] static extern int SizeofResource(IntPtr mod,IntPtr res);
    [DllImport("user32")] public static extern IntPtr LoadImageW(IntPtr mod,IntPtr id,int type,int w,int h,int flags);
    [DllImport("user32")] public static extern bool DrawIconEx(IntPtr dc,int x,int y,IntPtr icon,int w,int h,int step,IntPtr brush,int flags);
    [DllImport("user32")] public static extern bool DestroyIcon(IntPtr icon);

    static byte[] Read(IntPtr mod,int id,int type) {
        IntPtr res=FindResourceW(mod,(IntPtr)id,(IntPtr)type);
        if(res==IntPtr.Zero) throw new Exception("Missing resource "+id);
        byte[] data=new byte[SizeofResource(mod,res)];
        Marshal.Copy(LockResource(LoadResource(mod,res)),data,0,data.Length);
        return data;
    }
    public static string Manifest(IntPtr mod) {
        return System.Text.Encoding.UTF8.GetString(Read(mod,1,24)).TrimEnd('\0');
    }
    public static void Check(IntPtr mod,int[] sizes) {
        byte[] group=Read(mod,101,14);
        if(BitConverter.ToUInt16(group,4)!=sizes.Length) throw new Exception("Wrong icon count");
        for(int k=0;k<sizes.Length;k++){
            int n=sizes[k], entry=6+14*k, stride=((n+31)/32)*4;
            byte[] b=Read(mod,BitConverter.ToUInt16(group,entry+12),3);
            if(group[entry]!=n%256 || group[entry+1]!=n%256 || BitConverter.ToInt32(b,4)!=n ||
               BitConverter.ToInt32(b,8)!=2*n || BitConverter.ToInt16(b,14)!=32 ||
               b.Length!=40+4*n*n+n*stride) throw new Exception("Invalid DIB "+n);
            int partial=0;
            for(int j=0;j<n;j++) for(int i=0;i<n;i++){
                int p=40+4*(j*n+i), a=b[p+3], rgb=BitConverter.ToInt32(b,p)&0xffffff;
                bool masked=(b[40+4*n*n+j*stride+i/8] & (128>>(i%8)))!=0;
                if(masked!=(a==0)) throw new Exception("Wrong AND mask at "+n);
                if(a>0 && a<255) partial++;
                // Check exact colours for pixels wholly within one region.
                double x=(2.0*i+1)/n-1, y=(2.0*j+1)/n-1, margin=Math.Sqrt(2)/n;
                double hex=Math.Max(Math.Abs(y),0.866*Math.Abs(x)+0.5*Math.Abs(y));
                double r=Math.Sqrt(x*x+y*y);
                if(hex>0.85+margin){
                    if(a!=0) throw new Exception("Opaque corner at "+n);
                    continue;
                }
                if(hex>0.85-margin) continue;
                if(a!=255) throw new Exception("Interior alpha at "+n);
                if(Math.Abs(r-0.29)<=margin || Math.Abs(r-0.47)<=margin || Math.Abs(r-0.70)<=margin) continue;
                bool brass=r<0.29 || (r>0.47 && r<0.70);
                if(brass && Math.Abs(y-x)<=2.0/n) continue;
                int expected=brass ? (y>x ? 0xeec97e : 0xbb8836) : 0x373a3d;
                if(rgb!=expected) throw new Exception("Colour mismatch at "+n+" ("+i+","+j+")");
            }
            if(partial==0) throw new Exception("Missing antialiasing at "+n);
        }
    }
}
"@
}
[int[]]$sizes=16,20,24,32,40,48,64,96,128,256
$module=[RivetIcon]::LoadLibraryEx((Resolve-Path -LiteralPath $Exe).Path,0,34)
if(!$module.ToInt64()){throw 'Cannot load EXE resources'}
try{
    # Validate the same embedded data shown by Windows Explorer's Details tab.
    $cargo=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot '..\Cargo.toml')
    if($cargo -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"'){throw 'Cannot identify release version'}
    $product=$Matches[1]
    $file="$product.0"
    $v=(Get-Item -LiteralPath $Exe).VersionInfo
    $expected=@{
        FileDescription='Rivet File Manager'
        FileVersion=$file
        ProductName='Rivet'
        ProductVersion=$product
        CompanyName='Project Rivet'
        InternalName='Rivet'
        OriginalFilename='Rivet.exe'
        LegalCopyright="Copyright $([char]0xa9) 2026 Project Rivet"
    }
    foreach($field in $expected.Keys){
        if($v.$field -cne $expected[$field]){throw "Incorrect $field in Windows file properties"}
    }
    $fixedFile=$v.FileMajorPart,$v.FileMinorPart,$v.FileBuildPart,$v.FilePrivatePart -join '.'
    $fixedProduct=$v.ProductMajorPart,$v.ProductMinorPart,$v.ProductBuildPart,$v.ProductPrivatePart -join '.'
    [xml]$manifest=[RivetIcon]::Manifest($module)
    if($fixedFile -ne $file -or $fixedProduct -ne $file -or $manifest.assembly.assemblyIdentity.version -ne $file){
        throw "Version mismatch in executable or manifest, expected $file"
    }
    if(!$v.Language -or $v.IsPreRelease -or $v.IsDebug){throw 'Expected a localised release build'}
    "Verified $($v.FileDescription) $product, file and manifest $file, $($v.Language)."
    [RivetIcon]::Check($module,$sizes)
    $width=($sizes | Measure-Object -Sum).Sum+24*($sizes.Length+1)
    $bitmap=[Drawing.Bitmap]::new($width,560,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    $g.Clear([Drawing.Color]::White)
    $g.FillRectangle([Drawing.Brushes]::Black,0,280,$width,280)
    $x=24
    foreach($size in $sizes) {
        $icon=[RivetIcon]::LoadImageW($module,101,1,$size,$size,0)
        if(!$icon.ToInt64()){throw "Cannot load $size px icon"}
        try{
            foreach($centre in 140,420){
                $dc=$g.GetHdc()
                try{
                    if(![RivetIcon]::DrawIconEx($dc,$x,($centre-$size/2),$icon,$size,$size,0,0,3)){
                        throw "Cannot draw $size px icon"
                    }
                }finally{$g.ReleaseHdc($dc)}
                $bg=if($centre -eq 140){0xffffff}else{0}
                if(($bitmap.GetPixel($x,($centre-$size/2)).ToArgb() -band 0xffffff) -ne $bg){throw "Corner at $size"}
                if(($bitmap.GetPixel(($x+$size/2-2),($centre-1)).ToArgb() -band 0xffffff) -ne 0xeec97e){throw "Head at $size"}
            }
        }finally{[void][RivetIcon]::DestroyIcon($icon)}
        $x+=$size+24
    }
    if($Preview){$bitmap.Save([IO.Path]::GetFullPath($Preview),[Drawing.Imaging.ImageFormat]::Png)}
    "Verified group 101 DIBs, masks and Win32 light/dark draws at $sizes px."
}finally{
    if($g){$g.Dispose()}
    if($bitmap){$bitmap.Dispose()}
    [void][RivetIcon]::FreeLibrary($module)
}
