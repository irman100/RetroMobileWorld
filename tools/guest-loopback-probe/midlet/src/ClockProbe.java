import javax.microedition.midlet.MIDlet;
import javax.microedition.lcdui.Display;
public final class ClockProbe extends MIDlet {
    protected void startApp(){Display.getDisplay(this).setCurrent(new NetScreen());}
    protected void pauseApp(){}
    protected void destroyApp(boolean u){}
}
