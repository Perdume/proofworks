// Replay oracle for the Java checks in crates/pathguard/src/idiom.rs, run by
// Java 21 on idiom_cases.tsv (POSIX inputs). `java Idioms.java` writes
// ../../crates/pathguard/tests/data/idioms-java.tsv.

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiFunction;

public class Idioms {
    static final class Blocked extends RuntimeException {}

    public static void main(String[] args) throws IOException {
        Map<String, BiFunction<Path, String, String>> checks = new LinkedHashMap<>();
        checks.put("java.resolve-startswith", (base, p) -> {
            Path full = base.resolve(p);
            if (!full.startsWith(base)) throw new Blocked();
            return full.toString();
        });
        checks.put("java.resolve-normalize-startswith", (base, p) -> {
            Path full = base.resolve(p).normalize();
            if (!full.startsWith(base)) throw new Blocked();
            return full.toString();
        });
        checks.put("java.string-startswith", (base, p) -> {
            String full = base.resolve(p).normalize().toString();
            if (!full.startsWith(base.toString())) throw new Blocked();
            return full;
        });
        Path here = Path.of(System.getProperty("user.dir"));
        List<String> cases = Files.readAllLines(here.resolve("idiom_cases.tsv"), StandardCharsets.UTF_8);
        Path base = Path.of("/srv/app");
        List<String> out = new ArrayList<>();
        for (Map.Entry<String, BiFunction<Path, String, String>> c : checks.entrySet()) {
            for (String line : cases) {
                int tab = line.indexOf('\t');
                if (!line.substring(0, tab).equals("posix")) continue;
                String p = line.substring(tab + 1);
                String o;
                try {
                    o = "opens:" + c.getValue().apply(base, p);
                } catch (Blocked e) {
                    o = "blocked";
                } catch (InvalidPathException e) {
                    o = "error:InvalidPathException";
                }
                out.add(c.getKey() + "\t" + p + "\t" + o);
            }
        }
        Files.write(here.resolve("../../crates/pathguard/tests/data/idioms-java.tsv").normalize(), out, StandardCharsets.UTF_8);
        System.err.println("idioms-java.tsv: " + out.size() + " rows");
    }
}
