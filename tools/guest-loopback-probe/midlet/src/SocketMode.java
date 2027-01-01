final class SocketMode extends NetMode {
    void run(NetScreen screen) {
        screen.stage("TCP opening");
        javax.microedition.io.SocketConnection con=(javax.microedition.io.SocketConnection)
            javax.microedition.io.Connector.open("socket://127.0.0.1:18080");
        screen.stage("TCP opened");
        screen.result(con.getPort());
        con.close();
    }
}
