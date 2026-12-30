param([string]$From,[string]$To)
Add-Type -TypeDefinition @'
using System;using System.Collections.Generic;using System.Runtime.InteropServices;
public static class R{
 delegate bool T(IntPtr m,IntPtr t,IntPtr p);delegate bool N(IntPtr m,IntPtr t,IntPtr n,IntPtr p);delegate bool L(IntPtr m,IntPtr t,IntPtr n,ushort l,IntPtr p);
 [DllImport("kernel32",SetLastError=true,CharSet=CharSet.Unicode)]static extern IntPtr LoadLibraryExW(string f,IntPtr h,uint fl);
 [DllImport("kernel32")]static extern bool EnumResourceTypesW(IntPtr m,T f,IntPtr p);
 [DllImport("kernel32")]static extern bool EnumResourceNamesW(IntPtr m,IntPtr t,N f,IntPtr p);
 [DllImport("kernel32")]static extern bool EnumResourceLanguagesW(IntPtr m,IntPtr t,IntPtr n,L f,IntPtr p);
 [DllImport("kernel32")]static extern IntPtr FindResourceExW(IntPtr m,IntPtr t,IntPtr n,ushort l);
 [DllImport("kernel32")]static extern IntPtr LoadResource(IntPtr m,IntPtr r);[DllImport("kernel32")]static extern IntPtr LockResource(IntPtr r);[DllImport("kernel32")]static extern uint SizeofResource(IntPtr m,IntPtr r);
 [DllImport("kernel32",SetLastError=true,CharSet=CharSet.Unicode)]static extern IntPtr BeginUpdateResourceW(string f,bool d);
 [DllImport("kernel32",SetLastError=true)]static extern bool UpdateResourceW(IntPtr h,IntPtr t,IntPtr n,ushort l,IntPtr d,uint c);
 [DllImport("kernel32",SetLastError=true)]static extern bool EndUpdateResourceW(IntPtr h,bool x);
 public static string Go(string a,string b){
  IntPtr m=LoadLibraryExW(a,IntPtr.Zero,2);if(m==IntPtr.Zero)throw new Exception("load");
  IntPtr h=BeginUpdateResourceW(b,false);if(h==IntPtr.Zero)throw new Exception("begin "+Marshal.GetLastWin32Error());
  var o=new List<string>();bool bad=false;
  EnumResourceTypesW(m,(x,t,p)=>{EnumResourceNamesW(m,t,(y,t2,n,q)=>{EnumResourceLanguagesW(m,t2,n,(z,t3,n2,l,r)=>{
   IntPtr f=FindResourceExW(m,t3,n2,l);uint s=SizeofResource(m,f);if(!UpdateResourceW(h,t3,n2,l,LockResource(LoadResource(m,f)),s))bad=true;
   o.Add(((long)t3<65536?((long)t3).ToString():"str")+"/"+((long)n2<65536?((long)n2).ToString():"str")+"/"+l+": "+s);return true;},IntPtr.Zero);return true;},IntPtr.Zero);return true;},IntPtr.Zero);
  if(bad||!EndUpdateResourceW(h,false))throw new Exception("write "+Marshal.GetLastWin32Error());
  return string.Join("\n",o.ToArray());}}
'@
[R]::Go($From,$To)
