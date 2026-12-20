using System;
using System.IO;
using System.Text;
using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;
using System.Security.Cryptography;
using System.Reflection;

[assembly: AssemblyTitle("Discord Voice Bridge")]
[assembly: AssemblyVersion("1.2.0.0")]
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
        ClientSize=new Size(524,380);
        Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        BackColor=Artwork.Paper; ForeColor=Artwork.Ink;
        var mast=new Panel{BackColor=Color.FromArgb(239,237,228)};
        mast.Paint+=delegate(object sender,PaintEventArgs e) {
            var g=e.Graphics;
            g.TranslateTransform(27,21);
            Artwork.Mark(g,54,54);
            g.ResetTransform();
            using(var title=new Font("Segoe UI",18,FontStyle.Bold))
            using(var detail=new Font("Consolas",9,FontStyle.Bold))
            using(var brush=new SolidBrush(Artwork.Ink)){
                g.DrawString(Text,title,brush,92,15);
                g.DrawString("16 CH   /   AUDIO MIXER",detail,brush,96,54);
                g.FillRectangle(brush,0,91,524,3);
                g.FillRectangle(brush,429,30,67,28);
                using(var paper=new SolidBrush(Artwork.Paper))g.DrawString("v1.2.0",detail,paper,439,36);
            }
        };
        Place(mast,0,0,524,94);
        Place(new Label{Text="Bot トークン",Font=new Font(Font,FontStyle.Bold)},25,119,171,24);
        var help=new LinkLabel{Text="初回設定ガイドを開く ↗",LinkColor=Color.FromArgb(160,50,10),
            TextAlign=ContentAlignment.MiddleRight,ActiveLinkColor=Artwork.Ink};
        help.LinkClicked+=delegate{Open(Path.Combine(Root,"使い方.html"));};
        Place(help,303,115,194,26);
        var field=new Panel{BackColor=Color.White};
        field.Paint+=delegate(object sender,PaintEventArgs e) {
            using(var pen=new Pen(token.Focused?Color.FromArgb(193,66,15):Color.FromArgb(121,119,110),token.Focused?2:1))
                e.Graphics.DrawRectangle(pen,0,0,field.Width-1,field.Height-1);
        };
        token.GotFocus+=delegate{field.Invalidate();};
        token.LostFocus+=delegate{field.Invalidate();};
        Place(field,28,148,468,39);
        token.BorderStyle=BorderStyle.None;
        token.Font=new Font("Segoe UI",11);
        token.SetBounds(10,7,445,24);
        field.Controls.Add(token);
        Place(save,28,197,468,28);
        Place(note,25,238,474,54); note.ForeColor=Color.FromArgb(81,80,72);
        run.Text="Bot を起動"; demo.Text="デモを試す";
        Place(run,28,301,268,48); Place(demo,310,301,186,48);
        foreach(Button b in new Button[]{run,demo}) {
            b.FlatStyle=FlatStyle.Flat; b.FlatAppearance.BorderSize=0;
            b.Font=new Font(Font.FontFamily,11,FontStyle.Bold);
            b.Cursor=Cursors.Hand;
            b.BackColor=b==run?Artwork.Orange:Artwork.Ink;
            b.ForeColor=b==run?Artwork.Ink:Artwork.Paper;
            b.FlatAppearance.MouseOverBackColor=b==run?Color.FromArgb(255,138,86):Color.FromArgb(65,66,60);
            b.FlatAppearance.MouseDownBackColor=b==run?Color.FromArgb(233,90,31):Color.Black;
            b.Paint+=delegate(object sender,PaintEventArgs e){
                using(var brush=new SolidBrush(b.ForeColor)){
                    if(b==run) e.Graphics.FillPolygon(brush,new Point[]{new Point(22,17),new Point(22,31),new Point(33,24)});
                    else if(service!=null)e.Graphics.FillRectangle(brush,17,19,10,10);
                    else for(int k=0;k<5;k++){
                        int height=6+(2-Math.Abs(2-k))*6;
                        e.Graphics.FillRectangle(brush,16+4*k,24-height/2,2,height);
                    }
                }
            };
        }
        Shown+=delegate{token.Focus();};
        run.Click+=delegate{if(service==null) StartBridge(false); else if(ready) Open(Url);};
        demo.Click+=delegate{if(service==null) StartBridge(true);else StopBridge();};
        AcceptButton=run;
        tray.Icon=Icon; tray.Text=Text;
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
        note.Text=save.Checked?"空欄なら保存済みのトークンを使います。\n保存を解除するには終了後に token.dpapi を削除します。":"トークンの取得方法は初回設定ガイドをご覧ください。\n音量や出力先の確認だけなら、デモをすぐに試せます。";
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
