using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;

// One vector drawing for the launcher, tray and executable.
static class Artwork {
    public static readonly Color Ink=Color.FromArgb(36,37,32);
    public static readonly Color Paper=Color.FromArgb(255,253,246);
    public static readonly Color Orange=Color.FromArgb(255,104,46);

    static void Rounded(Graphics g, Brush brush, int x,int y,int w,int h,int r) {
        using(var path=new GraphicsPath()) {
            int d=r*2;
            path.AddArc(x,y,d,d,180,90);
            path.AddArc(x+w-d,y,d,d,270,90);
            path.AddArc(x+w-d,y+h-d,d,d,0,90);
            path.AddArc(x,y+h-d,d,d,90,90);
            path.CloseFigure();
            g.FillPath(brush,path);
        }
    }

    public static void Mark(Graphics g,float width,float height) {
        var state=g.Save();
        g.SmoothingMode=SmoothingMode.AntiAlias;
        float scale=Math.Min(width,height)/64f;
        g.TranslateTransform((width-64*scale)/2,(height-64*scale)/2);
        g.ScaleTransform(scale,scale);
        using(var ink=new SolidBrush(Ink))
        using(var paper=new SolidBrush(Paper))
        using(var hot=new SolidBrush(Orange)) {
            Rounded(g,hot,1,1,62,62,14);
            int[] x={10,17,24,32,40,47,54};
            int[] h={3,11,19,8,15,9,3};
            for(int i=0;i<x.Length;i++) {
                if(width<24 && (i==0 || i==6))continue;
                int cx=width<24?12+(i-1)*10:x[i];
                Rounded(g,i<4?ink:paper,cx-3,29-h[i],6,6+2*h[i],3);
            }
        }
        g.Restore(state);
    }

#if MAKE_ICON
    public static void Main(string[] args) {
        int[] sizes={16,24,32,48,64,128,256};
        using(var output=new BinaryWriter(File.Create(args[0]))) {
            output.Write((ushort)0);output.Write((ushort)1);output.Write((ushort)sizes.Length);
            int offset=6+16*sizes.Length;
            var images=new MemoryStream();
            foreach(int size in sizes) {
                using(var image=new Bitmap(size,size))
                using(var png=new MemoryStream()) {
                    using(var g=Graphics.FromImage(image))Mark(g,size,size);
                    image.Save(png,ImageFormat.Png);
                    output.Write((byte)(size%256));output.Write((byte)(size%256));
                    output.Write((ushort)0);output.Write((ushort)1);output.Write((ushort)32);
                    output.Write((int)png.Length);output.Write(offset);
                    offset+=(int)png.Length;
                    png.WriteTo(images);
                }
            }
            output.Write(images.ToArray());
        }
    }
#endif
}
