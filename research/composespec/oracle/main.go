// composespec oracle: what `docker compose config` prints, computed by docker
// compose v5.7.1's own command code (github.com/docker/compose/v5/cmd/compose,
// pinned with every dependency, compose-go v2.16.2 among them, by go.mod and
// go.sum) run in this process, the way the docker CLI runs the compose plugin.
//
// Reads one JSON case per line on stdin and writes one JSON result per line:
//
//	{"id":..., "dir":"/abs/dir", "files":{"compose.yaml":"..."}, "env":{"K":"V"},
//	 "cwd":"sub", "config_files":[...], "env_files":[...], "profiles":[...],
//	 "project_name":"", "project_dir":""}
//	-> {"id":..., "ok":true, "yaml":"...", "warnings":[...]}
//	-> {"id":..., "ok":false, "error":"...", "warnings":[...]}
//
// Each case is written under dir (removed first), the process environment is
// replaced by env, the working directory is dir/cwd, and the command line is
//
//	docker compose [--file=F]... [--env-file=E]... [--profile=P]...
//	    [--project-name=N] [--project-directory=D] config
//
// "yaml" is what the command writes to stdout, "error" what the docker CLI
// prints for the error it returns, "warnings" the messages logrus logs at
// warning level, as "warning: <message>".
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sort"
	"strings"

	dockercli "github.com/docker/cli/cli"
	"github.com/docker/cli/cli/command"
	"github.com/docker/cli/cli/flags"
	commands "github.com/docker/compose/v5/cmd/compose"
	"github.com/docker/compose/v5/pkg/api"
	"github.com/sirupsen/logrus"
	"github.com/spf13/cobra"
)

type Case struct {
	ID          string            `json:"id"`
	Dir         string            `json:"dir"`
	Files       map[string]string `json:"files"`
	Env         map[string]string `json:"env"`
	Cwd         string            `json:"cwd"`
	ConfigFiles []string          `json:"config_files"`
	EnvFiles    []string          `json:"env_files"`
	Profiles    []string          `json:"profiles"`
	ProjectName string            `json:"project_name"`
	ProjectDir  string            `json:"project_dir"`
}

type Result struct {
	ID       string   `json:"id"`
	OK       bool     `json:"ok"`
	YAML     string   `json:"yaml,omitempty"`
	Error    string   `json:"error,omitempty"`
	Warnings []string `json:"warnings"`
}

type msgOnly struct{}

func (msgOnly) Format(e *logrus.Entry) ([]byte, error) {
	return []byte(e.Level.String() + ": " + e.Message + "\n"), nil
}

func materialize(c *Case) error {
	if !filepath.IsAbs(c.Dir) || len(c.Dir) < 6 {
		return fmt.Errorf("refusing case dir %q", c.Dir)
	}
	if err := os.RemoveAll(c.Dir); err != nil {
		return err
	}
	if err := os.MkdirAll(c.Dir, 0o755); err != nil {
		return err
	}
	names := make([]string, 0, len(c.Files))
	for n := range c.Files {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, n := range names {
		p := filepath.Join(c.Dir, n)
		if strings.HasSuffix(n, "/") {
			if err := os.MkdirAll(p, 0o755); err != nil {
				return err
			}
			continue
		}
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			return err
		}
		if err := os.WriteFile(p, []byte(c.Files[n]), 0o644); err != nil {
			return err
		}
	}
	return nil
}

// Args is the docker compose command line of a case (flags in --name=value
// form, so a value starting with '-' stays a value).
func Args(c *Case) []string {
	var a []string
	for _, f := range c.ConfigFiles {
		a = append(a, "--file="+f)
	}
	for _, f := range c.EnvFiles {
		a = append(a, "--env-file="+f)
	}
	for _, p := range c.Profiles {
		a = append(a, "--profile="+p)
	}
	if c.ProjectName != "" {
		a = append(a, "--project-name="+c.ProjectName)
	}
	if c.ProjectDir != "" {
		a = append(a, "--project-directory="+c.ProjectDir)
	}
	return append(a, "config")
}

// config runs `docker compose <args>` as the docker CLI runs the plugin
// (cmd/main.go pluginMain, cli-plugins/plugin.Run) and returns its stdout.
func config(c *Case) ([]byte, error) {
	var out bytes.Buffer
	cli, err := command.NewDockerCli(
		command.WithOutputStream(&out),
		command.WithErrorStream(io.Discard),
		command.WithInputStream(io.NopCloser(strings.NewReader(""))),
	)
	if err != nil {
		return nil, fmt.Errorf("oracle: %w", err)
	}
	if err := cli.Initialize(flags.NewClientOptions()); err != nil {
		return nil, fmt.Errorf("oracle: %w", err)
	}
	compose := commands.RootCommand(cli, &commands.BackendOptions{})
	root := &cobra.Command{Use: "docker", SilenceUsage: true, SilenceErrors: true, TraverseChildren: true}
	root.AddCommand(compose)
	root.SetArgs(append([]string{"compose"}, Args(c)...))
	root.SetOut(io.Discard)
	root.SetErr(io.Discard)
	compose.SilenceUsage = true
	compose.SilenceErrors = true
	err = root.ExecuteContext(context.Background())
	if err != nil {
		var se dockercli.StatusError
		if errors.As(err, &se) && se.Status != "" {
			return nil, errors.New(se.Status)
		}
		return nil, err
	}
	return out.Bytes(), nil
}

func run(c *Case, logs *bytes.Buffer) (out []byte, err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("panic: %v", r)
		}
	}()
	if err := materialize(c); err != nil {
		return nil, fmt.Errorf("oracle: %w", err)
	}
	os.Clearenv()
	keys := make([]string, 0, len(c.Env))
	for k := range c.Env {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		os.Setenv(k, c.Env[k])
	}
	if err := os.Chdir(filepath.Join(c.Dir, c.Cwd)); err != nil {
		return nil, fmt.Errorf("oracle: %w", err)
	}
	// process-wide state the command may change
	api.Separator = "-"
	logrus.SetOutput(logs)
	logrus.SetFormatter(msgOnly{})
	logrus.SetLevel(logrus.WarnLevel)
	logs.Reset()
	return config(c)
}

func main() {
	logs := &bytes.Buffer{}
	in := bufio.NewReaderSize(os.Stdin, 1<<20)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	enc := json.NewEncoder(w)
	enc.SetEscapeHTML(false)
	for {
		line, err := in.ReadBytes('\n')
		if len(bytes.TrimSpace(line)) > 0 {
			var c Case
			if jerr := json.Unmarshal(line, &c); jerr != nil {
				fmt.Fprintln(os.Stderr, "oracle: bad case:", jerr)
				os.Exit(2)
			}
			out, rerr := run(&c, logs)
			res := Result{ID: c.ID, Warnings: []string{}}
			for _, l := range strings.Split(strings.TrimRight(logs.String(), "\n"), "\n") {
				if l != "" {
					res.Warnings = append(res.Warnings, l)
				}
			}
			if rerr != nil {
				res.Error = rerr.Error()
			} else {
				res.OK = true
				res.YAML = string(out)
			}
			if err := enc.Encode(res); err != nil {
				fmt.Fprintln(os.Stderr, "oracle:", err)
				os.Exit(2)
			}
			w.Flush()
		}
		if err == io.EOF {
			return
		}
		if err != nil {
			fmt.Fprintln(os.Stderr, "oracle:", err)
			os.Exit(2)
		}
	}
}
