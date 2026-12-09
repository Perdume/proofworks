module example.com/fx

go 1.22.0

toolchain go1.24.7

require (
	example.com/local v0.0.0
	github.com/google/uuid v1.6.0
	golang.org/x/mod v0.22.0
	golang.org/x/text v0.21.0
	rsc.io/quote v1.5.2
)

require rsc.io/sampler v1.3.0 // indirect

replace example.com/local => ./local

replace rsc.io/sampler => rsc.io/sampler v1.3.1

tool golang.org/x/mod/cmd/x

godebug default=go1.21

retract v0.9.0 // published by mistake
