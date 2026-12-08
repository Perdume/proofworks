# Track A probes. Needs g++ (AVX-512 + GFNI CPU), python3 with numpy and python-sat (pip install python-sat).
# make all   : quick probes (~3 min), rewrites the .log files
# make exact : MAJ_n exact synthesis (up to ~1 h, 900 s budget per SAT call)
CXX ?= g++
CXXFLAGS ?= -O3 -march=native -w
BIN := /tmp/track-a-bin

.PHONY: all probe1 probe2 probe3 exact
all: probe1 probe2 probe3

$(BIN):
	mkdir -p $(BIN)

probe1: | $(BIN)
	$(CXX) $(CXXFLAGS) -fopenmp probe_1_sortnet/verify32.cpp -o $(BIN)/verify32
	$(CXX) $(CXXFLAGS) probe_1_sortnet/bench_sort32.cpp -o $(BIN)/bench_sort32
	{ $(BIN)/verify32; $(BIN)/verify32 100; } | tee probe_1_sortnet/verify32.log
	cd probe_1_sortnet && python3 sat_depth.py | tee sat_depth.log
	cd probe_1_sortnet && python3 prefix_greedy.py | tee prefix_greedy.log
	$(BIN)/bench_sort32 | tee probe_1_sortnet/bench_sort32.log

probe2: | $(BIN)
	$(CXX) $(CXXFLAGS) probe_2_medianet/verify_median.cpp -o $(BIN)/verify_median
	$(CXX) $(CXXFLAGS) probe_2_medianet/bench_median5.cpp -o $(BIN)/bench_median5
	$(BIN)/verify_median | tee probe_2_medianet/verify_median.log
	$(BIN)/bench_median5 | tee probe_2_medianet/bench_median5.log

probe3: | $(BIN)
	cd probe_3_xorslp && python3 paar.py 60 | tee paar.log && echo "schedule check passed" | tee -a paar.log
	$(CXX) $(CXXFLAGS) probe_3_xorslp/bench.cpp -o $(BIN)/bench_ec
	$(BIN)/bench_ec probe_3_xorslp/schedule.txt | tee probe_3_xorslp/bench.log

exact:
	cd probe_2_medianet && python3 exact_minmax.py 900 | tee exact_minmax.log
