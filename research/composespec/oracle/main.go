// composespec oracle: what `docker compose config` prints, computed with
// compose-go (version pinned in go.mod) along the same path docker/compose
// v5.7.1 takes (cmd/compose/config.go runConfig, internal/projectloader).
//
// Reads one JSON case per line on stdin and writes one JSON result per line:
//
//	{"id":..., "dir":"/abs/dir", "files":{"compose.yaml":"..."}, "env":{"K":"V"},
//	 "cwd":"sub", "config_files":["-f", ...], "env_files":[...], "profiles":[...],
//	 "project_name":"", "project_dir":""}
//	-> {"id":..., "ok":true, "yaml":"...", "warnings":[...]}
//	-> {"id":..., "ok":false, "error":"...", "warnings":[...]}
//
// Each case is written under dir (removed first), the process environment is
// replaced by env, and the working directory is dir/cwd, so compose-go sees
// exactly what docker compose would see in a shell there.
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

	"github.com/compose-spec/compose-go/v2/cli"
	"github.com/compose-spec/compose-go/v2/types"
	"github.com/sirupsen/logrus"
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

// config mirrors docker/compose v5.7.1: configOptions.toProjectOptionsFns,
// ProjectOptions.toProjectOptions / projectloader.buildProjectOptions,
// projectloader.postProcessProject, runConfigInterpolate and runConfig.
func config(c *Case) ([]byte, error) {
	ctx := context.Background()
	fns := []cli.ProjectOptionsFn{
		cli.WithInterpolation(true),
		cli.WithResolvedPaths(true),
		cli.WithNormalization(true),
		cli.WithConsistency(true),
		cli.WithDefaultProfiles(c.Profiles...),
		cli.WithDiscardEnvFile,
		cli.WithWorkingDirectory(c.ProjectDir),
		cli.WithOsEnv,
	}
	if _, present := os.LookupEnv("PWD"); !present {
		if pwd, err := os.Getwd(); err == nil {
			fns = append(fns, cli.WithEnv([]string{"PWD=" + pwd}))
		}
	}
	fns = append(fns,
		cli.WithEnvFiles(c.EnvFiles...),
		cli.WithDotEnv,
		cli.WithConfigFileEnv,
		cli.WithDefaultConfigPath,
		cli.WithEnvFiles(c.EnvFiles...),
		cli.WithDotEnv,
		cli.WithDefaultProfiles(c.Profiles...),
		cli.WithName(c.ProjectName),
	)
	po, err := cli.NewProjectOptions(c.ConfigFiles, fns...)
	if err != nil {
		return nil, err
	}
	project, err := po.LoadProject(ctx)
	if err != nil {
		return nil, err
	}
	// postProcessProject
	if project.Name == "" {
		return nil, errors.New("project name can't be empty. Use ProjectName option to set a valid name")
	}
	project, err = project.WithServicesEnabled()
	if err != nil {
		return nil, err
	}
	project, err = project.WithSelectedServices(nil)
	if err != nil {
		return nil, err
	}
	project = project.WithoutUnnecessaryResources()
	// runConfigInterpolate
	project, err = project.WithServicesEnvironmentResolved(true)
	if err != nil {
		return nil, err
	}
	if err := project.CheckContainerNameUnicity(); err != nil {
		return nil, err
	}
	content, err := project.MarshalYAML()
	if err != nil {
		return nil, err
	}
	// runConfig
	return bytes.ReplaceAll(content, []byte{'$'}, []byte{'$', '$'}), nil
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
	logs.Reset()
	return config(c)
}

func main() {
	logs := &bytes.Buffer{}
	logrus.SetOutput(logs)
	logrus.SetFormatter(msgOnly{})
	logrus.SetLevel(logrus.WarnLevel)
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

var _ = types.Project{}
