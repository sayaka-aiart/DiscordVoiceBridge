// Run only in a fresh test extraction. No real credentials or network connection.
using System;
using System.Reflection;
using System.IO;
using System.Windows.Forms;
using System.Diagnostics;
using System.Drawing;
using System.Net;
using System.Text;

class Check {
    static Type program = Assembly.LoadFrom("DiscordVoiceBridge.exe").GetType("Launcher");
    static object Call(string name,params object[] args) {
        return program.GetMethod(name,BindingFlags.NonPublic|BindingFlags.Static).Invoke(null,args);
    }
    static string Api(string data) {
        Console.WriteLine(DateTime.Now+" "+data);
        using(var client=new WebClient()){
            client.Proxy=null;
            client.Headers["Origin"]="http://127.0.0.1:47838";
            client.Headers["X-Bridge"]="1";
            client.Encoding=Encoding.UTF8;
            return client.UploadString("http://127.0.0.1:47838/api","POST",data);
        }
    }
    static void Require(bool value,string error) { if(!value)throw new Exception(error); }
    [STAThread] static void Main(string[] args) {
        Require(!File.Exists("token.dpapi"),"Use a fresh extraction");
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using(var form=(Form)Activator.CreateInstance(program)) {
            using(var bmp=new Bitmap(form.ClientSize.Width,form.ClientSize.Height)){
                using(var graphics=Graphics.FromImage(bmp)) graphics.Clear(form.BackColor);
                foreach(Control c in form.Controls){
                    c.CreateControl();
                    c.DrawToBitmap(bmp,c.Bounds);
                }
                bmp.Save("preview.png",System.Drawing.Imaging.ImageFormat.Png);
            }
        }
        if(Array.IndexOf(args,"--preview")>=0)return;
        string placeholder="local QA "+Guid.NewGuid();
        File.WriteAllBytes("token.dpapi",(byte[])Call("Protect",placeholder));
        Require((string)Call("ReadSaved")==placeholder,"DPAPI");
        Console.WriteLine("Launcher and DPAPI OK");
        var info=(ProcessStartInfo)Call("ServiceInfo",true,"");
        Require(!info.EnvironmentVariables.ContainsKey("DISCORD_BOT_TOKEN"),"Token in demo");
        info.EnvironmentVariables["BRIDGE_PORT"]="47838";
        info.EnvironmentVariables["VTC_LINK_BASE"]="ZipTest"+Guid.NewGuid().ToString("N");
        using(var service=Process.Start(info)) {
            try {
                service.ErrorDataReceived+=delegate(object sender,DataReceivedEventArgs e){Console.WriteLine(e.Data);};
                service.BeginErrorReadLine();
                Require(service.StandardOutput.ReadLine()=="http://127.0.0.1:47838","Failed to start demo");
                Require(Api("{\"action\":\"join\",\"id\":\"demo\"}").Contains("\"demo\":true"),"Demo mode");
                var elapsed=Stopwatch.StartNew();
                Api("{\"action\":\"route\",\"id\":\"1\",\"slot\":16,\"room\":\"demo\"}");
                Console.WriteLine("Output start (ms): "+elapsed.ElapsedMilliseconds);
                Require(elapsed.ElapsedMilliseconds<5000,"Slow route");
                System.Threading.Thread.Sleep(600);
                Console.WriteLine(DateTime.Now+" Reader start");
                var input=new ProcessStartInfo(Path.GetFullPath("app/voice-link.exe"),"read 16"){
                    UseShellExecute=false,RedirectStandardOutput=true,CreateNoWindow=true
                };
                input.EnvironmentVariables["VTC_LINK_BASE"]=info.EnvironmentVariables["VTC_LINK_BASE"];
                using(var reader=Process.Start(input)){
                    try {
                        var buf=new byte[3840];
                        Console.WriteLine(DateTime.Now+" Reading");
                        int audible=0;
                        for(int frame=0;frame<500 && audible<20;frame++) {
                            int n=reader.StandardOutput.BaseStream.Read(buf,0,buf.Length);
                            if(n==0)break;
                            for(int i=0;i+4<=n;i+=4) {
                                if(Math.Abs(BitConverter.ToSingle(buf,i))>0.01){audible++;break;}
                            }
                        }
                        Console.WriteLine("Slot 16 audible blocks: "+audible);
                        Require(audible>=20,"No audio");
                    } finally {Api("{\"action\":\"leave\"}");}
                    reader.StandardOutput.BaseStream.CopyTo(Stream.Null);
                    Require(reader.WaitForExit(4000),"PCM reader stayed active");
                }
            } finally {
                Console.WriteLine(DateTime.Now+" Closing");
                service.StandardInput.Close();
                Require(service.WaitForExit(5000),"Server still active");
                Require(service.ExitCode==0,"Unexpected exit");
            }
        }
        Console.WriteLine("Shutdown OK");
    }
}
