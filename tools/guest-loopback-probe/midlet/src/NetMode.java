class NetMode {
    void run(NetScreen screen) {
        screen.stage("HTTP opening");
        javax.microedition.io.HttpConnection con=(javax.microedition.io.HttpConnection)
            javax.microedition.io.Connector.open("http://127.0.0.1:18080/hello");
        screen.stage("HTTP opened, requesting");
        int result=con.getResponseCode();
        screen.stage("HTTP code");
        screen.result(result);
        con.close();
    }
}
