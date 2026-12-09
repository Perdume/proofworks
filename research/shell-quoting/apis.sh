#!/usr/bin/env bash
# How common process APIs pass arguments: with or without a shell.
# Each line prints the words the program received as [word]. Usage: apis.sh
cd "$(mktemp -d)" || exit 2
run() { printf '\n## %s\n$ %s\n' "$1" "$2"; bash -c "$2" 2>&1; }

run "Python: list, no shell (argv as given)" \
  "python3 -c 'import subprocess; subprocess.run([\"printf\", \"[%s]\\n\", \"a b\", \"it'\\''s\"])'"
run "Python: list with shell=True: only the first item is the script, the rest become \$0, \$1 of sh" \
  "python3 -c 'import subprocess; subprocess.run([\"printf \\\"[%s]\\\\n\\\" x\", \"a b\"], shell=True)'"
run "Python: shlex.join, then shell=True" \
  "python3 -c 'import shlex, subprocess; c = shlex.join([\"printf\", \"[%s]\\n\", \"a b\", \"it'\\''s\"]); print(c); subprocess.run(c, shell=True)'"
run "Node: spawn with shell:true joins args with spaces, unquoted" \
  "node -e 'require(\"child_process\").spawnSync(\"printf\", [\"[%s]\\\\n\", \"a b\", \"it'\\''s\"], {shell: true, stdio: \"inherit\"})'"
run "Node: execFile/spawn without shell (argv as given)" \
  "node -e 'require(\"child_process\").spawnSync(\"printf\", [\"[%s]\\\\n\", \"a b\", \"it'\\''s\"], {stdio: \"inherit\"})'"
run "Node version" "node --version"
cat > Exec.java <<'J'
public class Exec { public static void main(String[] a) throws Exception {
  Process p = Runtime.getRuntime().exec(new String[]{"printf", "[%s]\\n", "a b"}); p.getInputStream().transferTo(System.out); p.waitFor();
  System.out.println("-- Runtime.exec(String):");
  @SuppressWarnings("deprecation") Process q = Runtime.getRuntime().exec("printf [%s]\\n 'a b'"); q.getInputStream().transferTo(System.out); q.waitFor(); } }
J
run "Java: Runtime.exec(String[]) vs Runtime.exec(String) (splits on whitespace, quotes are not special)" "env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java Exec.java"
run "Ruby: system with several arguments (no shell) vs one string (shell)" \
  "ruby -e 'system(\"printf\", \"[%s]\\n\", \"a b\"); system(\"printf \\\"[%s]\\\\n\\\" a b\")'"
run "PHP: escapeshellarg on POSIX" "php -r 'echo escapeshellarg(\"it\\x27s\"), \"\\n\";'"
run "Perl: system LIST (no shell) vs system STRING (shell)" \
  "perl -e 'system(\"printf\", \"[%s]\\n\", \"a b\"); system(q{printf \"[%s]\\n\" a b})'"
cat > main.go <<'G'
package main
import ("os"; "os/exec")
func main() { c := exec.Command("printf", "[%s]\n", "a b", "it's"); c.Stdout = os.Stdout; c.Run() }
G
run "Go: exec.Command (no shell)" "go run main.go"
run "ssh-style joining: ssh host ls 'my file' sends the text \`ls my file\` (args joined with spaces) to the remote shell; simulated with sh -c \"\$*\"" \
  "set -- printf '[%s]\n' 'my file'; sh -c \"\$*\""
run "make: \$ in a recipe is make's; \$\$ reaches the shell" \
  "printf 'all:\n\t@printf \"[%%s]\\\\n\" \"\$\$HOME\" \"\$HOME\" '\"'\"'\$\$1'\"'\"'\n' > Makefile; cat Makefile; HOME=/home/u make -s"
