// Spring Boot (Spring MVC on embedded Tomcat) probe for research/corsguard/frameworks.
//
//   java -cp <classpath>:<classes> probe.Probe ../cases.json
//
// Prints JSON lines (see ../run.py) on the original stdout; Spring's own output
// goes to stderr. Each config starts a fresh Spring Boot application on an
// ephemeral port and sends every request over a raw socket, so duplicate
// header lines and Tomcat's own error handling are recorded as a browser
// would receive them.

package probe;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import org.springframework.boot.SpringBootVersion;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.boot.builder.SpringApplicationBuilder;
import org.springframework.context.ConfigurableApplicationContext;
import org.springframework.context.annotation.Profile;
import org.springframework.core.SpringVersion;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.CrossOrigin;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestMethod;
import org.springframework.web.bind.annotation.RestController;
import org.springframework.web.servlet.config.annotation.CorsRegistration;
import org.springframework.web.servlet.config.annotation.CorsRegistry;
import org.springframework.web.servlet.config.annotation.WebMvcConfigurer;

import tools.jackson.databind.JsonNode;
import tools.jackson.databind.ObjectMapper;

public class Probe {
    static final ObjectMapper JSON = new ObjectMapper();
    static PrintStream OUT;

    /** The config the next application context applies (null: @CrossOrigin profile). */
    static JsonNode CFG;

    @SpringBootApplication
    public static class App implements WebMvcConfigurer {
        @Override
        public void addCorsMappings(CorsRegistry registry) {
            if (CFG == null) {
                return;
            }
            CorsRegistration r = registry.addMapping("/**");
            apply(CFG, r, new ArrayList<>());
        }
    }

    @RestController
    @Profile("plain")
    public static class Plain {
        @RequestMapping(path = "/r", method = {RequestMethod.GET, RequestMethod.POST, RequestMethod.PUT,
                RequestMethod.DELETE, RequestMethod.PATCH})
        public ResponseEntity<String> r() {
            return ResponseEntity.ok().header("X-Handler", "hit").header("X-Total-Count", "5")
                    .header("Content-Type", "text/plain").body("ok");
        }

        @GetMapping("/boom")
        public String boom() {
            throw new RuntimeException("boom");
        }
    }

    @RestController
    @Profile("annotation")
    @CrossOrigin
    public static class Annotated {
        @RequestMapping(path = "/r", method = {RequestMethod.GET, RequestMethod.POST, RequestMethod.PUT,
                RequestMethod.DELETE, RequestMethod.PATCH})
        public ResponseEntity<String> r() {
            return ResponseEntity.ok().header("X-Handler", "hit").header("X-Total-Count", "5")
                    .header("Content-Type", "text/plain").body("ok");
        }

        @GetMapping("/boom")
        public String boom() {
            throw new RuntimeException("boom");
        }
    }

    static String[] strings(JsonNode n) {
        List<String> l = new ArrayList<>();
        if (n.isString()) {
            l.add(n.asString());
        } else {
            for (JsonNode e : n) {
                l.add(e.asString());
            }
        }
        return l.toArray(new String[0]);
    }

    static String javaList(String[] l) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < l.length; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            sb.append('"').append(l[i]).append('"');
        }
        return sb.toString();
    }

    /** Applies the abstract config to r (when r is non-null) and returns the Java source it stands for, or null if not expressible. */
    static String apply(JsonNode c, CorsRegistration r, List<String> src) {
        JsonNode o = c.get("origins");
        if (o.isString() && o.asString().equals("default")) {
            // registry.addMapping("/**") with nothing else
        } else if (o.isString() || o.isArray()) {
            String[] l = strings(o);
            if (r != null) r.allowedOrigins(l);
            src.add(".allowedOrigins(" + javaList(l) + ")");
        } else if (o.has("pattern")) {
            String p = o.get("pattern").asString();
            if (r != null) r.allowedOriginPatterns(p);
            src.add(".allowedOriginPatterns(\"" + p + "\")");
        } else {
            return null;
        }
        if (c.has("credentials") && c.get("credentials").asBoolean()) {
            if (r != null) r.allowCredentials(true);
            src.add(".allowCredentials(true)");
        }
        if (c.has("methods")) {
            String[] l = strings(c.get("methods"));
            if (r != null) r.allowedMethods(l);
            src.add(".allowedMethods(" + javaList(l) + ")");
        }
        if (c.has("headers")) {
            String[] l = strings(c.get("headers"));
            if (r != null) r.allowedHeaders(l);
            src.add(".allowedHeaders(" + javaList(l) + ")");
        }
        if (c.has("expose")) {
            String[] l = strings(c.get("expose"));
            if (r != null) r.exposedHeaders(l);
            src.add(".exposedHeaders(" + javaList(l) + ")");
        }
        if (c.has("max_age")) {
            long m = c.get("max_age").asLong();
            if (r != null) r.maxAge(m);
            src.add(".maxAge(" + m + ")");
        }
        if (c.has("private_network") && c.get("private_network").asBoolean()) {
            if (r != null) r.allowPrivateNetwork(true);
            src.add(".allowPrivateNetwork(true)");
        }
        return "registry.addMapping(\"/**\")" + String.join("", src);
    }

    static void emit(Map<String, Object> m) {
        OUT.println(JSON.writeValueAsString(m));
        OUT.flush();
    }

    static Map<String, Object> obj(Object... kv) {
        Map<String, Object> m = new LinkedHashMap<>();
        for (int i = 0; i < kv.length; i += 2) {
            m.put((String) kv[i], kv[i + 1]);
        }
        return m;
    }

    /** One HTTP/1.1 exchange over a raw socket: [status, [[name, value], ...]]. */
    static Object[] send(int port, JsonNode req) throws Exception {
        String body = req.has("body") ? req.get("body").asString() : "";
        StringBuilder sb = new StringBuilder();
        sb.append(req.get("method").asString()).append(' ').append(req.get("path").asString()).append(" HTTP/1.1\r\n");
        sb.append("Host: api.example\r\nConnection: close\r\n");
        Iterator<Map.Entry<String, JsonNode>> it = req.get("headers").properties().iterator();
        while (it.hasNext()) {
            Map.Entry<String, JsonNode> e = it.next();
            sb.append(e.getKey()).append(": ").append(e.getValue().asString()).append("\r\n");
        }
        if (!body.isEmpty()) {
            sb.append("Content-Length: ").append(body.getBytes(StandardCharsets.UTF_8).length).append("\r\n");
        }
        sb.append("\r\n").append(body);
        try (Socket s = new Socket("127.0.0.1", port)) {
            s.setSoTimeout(15000);
            OutputStream os = s.getOutputStream();
            os.write(sb.toString().getBytes(StandardCharsets.ISO_8859_1));
            os.flush();
            InputStream is = s.getInputStream();
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            int n;
            while ((n = is.read(b)) > 0) {
                buf.write(b, 0, n);
            }
            String resp = buf.toString(StandardCharsets.ISO_8859_1);
            int end = resp.indexOf("\r\n\r\n");
            if (end < 0) {
                return new Object[] {"error: no response", new ArrayList<>()};
            }
            String[] lines = resp.substring(0, end).split("\r\n");
            int status = Integer.parseInt(lines[0].split(" ")[1]);
            List<List<String>> headers = new ArrayList<>();
            for (int i = 1; i < lines.length; i++) {
                int c = lines[i].indexOf(':');
                headers.add(List.of(lines[i].substring(0, c), lines[i].substring(c + 1).trim()));
            }
            return new Object[] {status, headers};
        }
    }

    public static void main(String[] args) throws Exception {
        OUT = new PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), true, StandardCharsets.UTF_8);
        System.setOut(System.err);
        JsonNode cases = JSON.readTree(Files.readString(Path.of(args[0])));
        emit(obj("type", "meta", "framework", "spring", "versions",
                obj("spring-boot", SpringBootVersion.getVersion(), "spring-webmvc", SpringVersion.getVersion(),
                        "tomcat-embed-core", org.apache.catalina.util.ServerInfo.getServerNumber())));
        List<JsonNode> configs = new ArrayList<>();
        for (JsonNode c : cases.get("configs")) {
            configs.add(c);
        }
        for (JsonNode c : cases.get("extra_configs").get("spring")) {
            configs.add(c);
        }
        for (JsonNode c : configs) {
            String id = c.get("id").asString();
            String profile = "plain";
            String native_;
            if (id.equals("crossorigin-annotation")) {
                CFG = null;
                profile = "annotation";
                native_ = "@CrossOrigin on the @RestController class, no CorsRegistry mapping";
            } else {
                native_ = apply(c, null, new ArrayList<>());
                if (native_ == null) {
                    emit(obj("type", "config", "config", id, "na",
                            "CorsRegistration has no regex option (allowedOriginPatterns takes * wildcards and port lists)"));
                    continue;
                }
                CFG = c;
            }
            emit(obj("type", "config", "config", id, "native", native_));
            ConfigurableApplicationContext ctx = new SpringApplicationBuilder(App.class)
                    .profiles(profile)
                    .properties("server.port=0", "server.address=127.0.0.1", "spring.main.banner-mode=off",
                            "spring.jmx.enabled=false")
                    .run();
            try {
                int port = Integer.parseInt(ctx.getEnvironment().getProperty("local.server.port"));
                for (JsonNode req : cases.get("requests")) {
                    Object[] res = send(port, req);
                    emit(obj("type", "row", "config", id, "request", req.get("id").asString(), "status", res[0],
                            "headers", res[1]));
                }
            } finally {
                ctx.close();
            }
        }
    }
}
