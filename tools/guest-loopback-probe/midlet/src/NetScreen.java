import javax.microedition.lcdui.*;
final class NetScreen extends Canvas {
    private String state="Press LEFT/RIGHT for loopback only";
    private int code=0;
    private final NetMode[] modes={new NetMode(),new SocketMode()};
    void stage(String s){state=s;repaint();}
    void result(int n){code=n;repaint();}
    protected void keyPressed(int key){new Thread(new NetRunner(this,modes[key&1])).start();}
    protected void keyRepeated(int key){}
    protected void keyReleased(int key){}
    protected void paint(Graphics g){
        g.setColor(0xffffff);g.fillRect(0,0,320,240);g.setColor(0x111111);
        g.drawString("Local host-network test",10,20,20);
        g.drawString(state,10,60,20);
        g.drawString("127.0.0.1:18080 only",10,100,20);
        g.drawString(String.valueOf(code),10,140,20);
    }
}
