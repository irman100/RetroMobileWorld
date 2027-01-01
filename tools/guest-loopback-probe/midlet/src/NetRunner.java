final class NetRunner implements Runnable {
    private final NetScreen screen;
    private final NetMode mode;
    NetRunner(NetScreen s,NetMode m){screen=s;mode=m;}
    public void run(){mode.run(screen);}
}
