package javax.microedition.lcdui;
public abstract class Canvas extends Displayable { protected abstract void paint(Graphics g); protected void keyPressed(int x){} protected void keyRepeated(int x){} protected void keyReleased(int x){} public final void repaint(){}}
