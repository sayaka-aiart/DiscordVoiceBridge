using System;
using System.IO;
using System.Text;
using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;
using System.Security.Cryptography;
using System.Reflection;

[assembly: AssemblyTitle("Discord Voice Bridge")]
[assembly: AssemblyVersion("1.0.0.0")]
sealed class Launcher : Form {
    static readonly string Root = AppDomain.CurrentDomain.BaseDirectory;
    static readonly string Data = Path.Combine(Root,"token.dpapi");
    const string Url = "http://127.0.0.1:47831";
    readonly TextBox token = new TextBox { UseSystemPasswordChar=true, MaxLength=512 };
    readonly CheckBox save = new CheckBox { Text="この Windows ユーザー用に暗号化して保存する" };
    readonly NotifyIcon tray = new NotifyIcon();
    readonly Label note = new Label();
    readonly Button run = new Button(), demo = new Button();
    Process service;
    bool ready;

    [STAThread] static void Main() {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        bool first;
        using(var instance = new System.Threading.Mutex(true, @"Local\DiscordVoiceBridge.Portable.47831", out first)) {
            if(!first) { MessageBox.Show("すでに起動しています。タスクトレイの Discord Voice Bridge を確認してください。"); return; }
            using(var form = new Launcher()) Application.Run(form);
        }
    }
    void Place(Control item,int x,int y,int w,int h) {
        item.SetBounds(x,y,w,h); Controls.Add(item);
    }
    void ShowMain() {
        Show(); WindowState=FormWindowState.Normal; Activate();
    }
    static void Open(string path) {
        try { Process.Start(new ProcessStartInfo(path){UseShellExecute=true}); }
        catch { MessageBox.Show("開けませんでした。\n"+path); }
    }
    public Launcher() {
        Text="Discord Voice Bridge";
        Font=new Font("Yu Gothic UI",10);
        FormBorderStyle=FormBorderStyle.FixedSingle;
        MaximizeBox=false; StartPosition=FormStartPosition.CenterScreen;
        ClientSize=new Size(488,320);
        BackColor=Color.FromArgb(20,26,37); ForeColor=Color.White;
        Place(new Label{Text=Text,Font=new Font(Font.FontFamily,16,FontStyle.Bold)},22,16,450,40);
        Place(new Label{Text="Bot トークン"},24,68,150,26);
        var help=new LinkLabel{Text="初回設定ガイドを開く",LinkColor=Color.Aquamarine,VisitedLinkColor=Color.Aquamarine};
        help.LinkClicked+=delegate{Open(Path.Combine(Root,"使い方.html"));};
        Place(help,314,68,155,26);
        Place(token,24,96,440,30);
        Place(save,24,130,445,30);
        Place(note,24,170,440,58); note.ForeColor=Color.LightSteelBlue;
        run.Text="Bot を起動"; demo.Text="デモを試す";
        Place(run,24,244,214,48); Place(demo,250,244,214,48);
        foreach(Button b in new Button[]{run,demo}) {
            b.FlatStyle=FlatStyle.Flat; b.FlatAppearance.BorderSize=0;
            b.BackColor=b==run?Color.Aquamarine:Color.FromArgb(56,69,89);
        }
        run.ForeColor=Color.Black;
        run.Click+=delegate{if(service==null) StartBridge(false); else if(ready) Open(Url);};
        demo.Click+=delegate{if(service==null) StartBridge(true);else StopBridge();};
        AcceptButton=run;
        tray.Icon=SystemIcons.Application; tray.Text=Text;
        tray.DoubleClick+=delegate{ShowMain();};
        var menu=new ContextMenuStrip();
        menu.Items.Add("設定画面を開く",null,delegate{if(ready)Open(Url);else ShowMain();});
        menu.Items.Add("起動ウィンドウ",null,delegate{ShowMain();});
        menu.Items.Add("終了",null,delegate{Close();});
        tray.ContextMenuStrip=menu;
        FormClosing+=delegate{ StopBridge(); tray.Dispose(); };
        ResetForm();
    }
    void ResetForm() {
        ready=false; tray.Visible=false;
        token.Enabled=save.Enabled=run.Enabled=true;
        run.Text="Bot を起動"; demo.Text="デモを試す";
        save.Checked=File.Exists(Data);
        note.Text=save.Checked?"空欄なら保存済みのトークンを使います。\n保存を解除するには終了後に token.dpapi を削除します。":"初めての方はガイドをご覧ください。\nデモは Discord に接続せずに試せます。";
    }
    static byte[] Protect(string value) {
        return ProtectedData.Protect(Encoding.UTF8.GetBytes(value),null,DataProtectionScope.CurrentUser);
    }
    static string ReadSaved() {
        return Encoding.UTF8.GetString(ProtectedData.Unprotect(File.ReadAllBytes(Data),null,DataProtectionScope.CurrentUser));
    }
    static ProcessStartInfo ServiceInfo(bool isDemo,string value) {
        string dir=Path.Combine(Root,"app");
        var info=new ProcessStartInfo(Path.Combine(dir,"node.exe"),
            "--use-system-ca app.js --portable"+(isDemo?" --demo":"")) {
            WorkingDirectory=dir,UseShellExecute=false,CreateNoWindow=true,
            RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true
        };
        foreach(string key in new string[]{"NODE_OPTIONS","NODE_PATH","DISCORD_BOT_TOKEN","BRIDGE_PORT","VTC_LINK_BASE"})
            info.EnvironmentVariables.Remove(key);
        if(!isDemo) info.EnvironmentVariables["DISCORD_BOT_TOKEN"]=value;
        return info;
    }
    void StartBridge(bool isDemo) {
        string value="";
        if(!isDemo) {
            value=token.Text.Trim();
            try {
                if(value=="" && File.Exists(Data)) value=ReadSaved();
                if(value==""){note.Text="Bot トークンを入力してください。";return;}
                if(save.Checked && token.Text.Trim()!="") File.WriteAllBytes(Data,Protect(value));
            } catch { note.Text="保存先または Windows ユーザーを確認し、トークンを再入力してください。";return; }
        }
        try {
            var child=new Process{StartInfo=ServiceInfo(isDemo,value),EnableRaisingEvents=true,SynchronizingObject=this};
            child.Exited+=delegate{
                if(service!=child)return;
                service=null; child.Dispose(); ResetForm(); ShowMain();
                note.Text="動作が停止しました。ポート 47831 の重複と app フォルダーを確認してください。";
            };
            child.OutputDataReceived+=delegate(object sender,DataReceivedEventArgs e){
                if(e.Data!=Url || IsDisposed || !IsHandleCreated)return;
                BeginInvoke((Action)delegate{
                    if(service!=child)return;
                    ready=true; run.Enabled=true; tray.Visible=true;
                    note.Text=(isDemo?"デモ":"Bot")+" を起動中です。終了はトレイの右クリックから。";
                    Hide(); Open(Url);
                });
            };
            service=child;
            child.Start();
            child.StartInfo.EnvironmentVariables.Remove("DISCORD_BOT_TOKEN");
            token.Clear(); token.Enabled=save.Enabled=run.Enabled=false;
            run.Text="設定画面を開く"; demo.Text="停止"; note.Text="起動しています…";
            child.BeginOutputReadLine(); child.BeginErrorReadLine();
        } catch { StopBridge(); note.Text="起動できません。ZIP をフォルダーごと展開してください。"; }
    }
    void StopBridge() {
        var child=service; service=null;
        if(child!=null) {
            try {
                child.StandardInput.Close();
                if(!child.WaitForExit(3000))child.Kill();
            } catch(InvalidOperationException) {}
            finally {child.Dispose();}
        }
        ResetForm();
    }
}
