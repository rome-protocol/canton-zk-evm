// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//
// Runs a circuit's witness library, built the way ZisK's setup builds one, on lines of input
// values, and prints the circuit's outputs: one line of decimal numbers in (the main inputs in
// declaration order), one line out (the main outputs in declaration order), or `refused` when the
// witness code finds a constraint the inputs break (it says which on standard error).
//
// Usage: run_witness <library.so> <circuit.dat> <number of inputs> <number of outputs>

#include <dlfcn.h>

#include <cstdint>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

typedef void *(*InitCircuit)(char *);
typedef int64_t (*GetWitness)(uint64_t *, void *, void *, uint64_t);
typedef uint64_t (*SizeWitness)();

static const uint64_t P = 0xFFFFFFFF00000001ULL;

int main(int argc, char **argv)
{
    if (argc != 5) {
        std::cerr << "usage: run_witness <library.so> <circuit.dat> <inputs> <outputs>\n";
        return 2;
    }
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) {
        std::cerr << dlerror() << "\n";
        return 1;
    }
    InitCircuit init = (InitCircuit)dlsym(lib, "initCircuit");
    GetWitness get = (GetWitness)dlsym(lib, "getWitness");
    SizeWitness size = (SizeWitness)dlsym(lib, "getSizeWitness");
    if (!init || !get || !size) {
        std::cerr << "the library lacks initCircuit, getWitness or getSizeWitness\n";
        return 1;
    }
    void *circuit = init(argv[2]);
    if (!circuit) {
        std::cerr << "cannot load " << argv[2] << "\n";
        return 1;
    }
    const size_t n_in = std::stoul(argv[3]);
    const size_t n_out = std::stoul(argv[4]);
    std::vector<uint64_t> w(size());
    if (w.size() < 1 + n_out) {
        std::cerr << "the witness is shorter than its outputs\n";
        return 1;
    }
    std::string line;
    while (std::getline(std::cin, line)) {
        std::istringstream s(line);
        std::vector<uint64_t> in(n_in);
        for (uint64_t &x : in) {
            if (!(s >> x) || x >= P) {
                std::cerr << "each line needs " << n_in << " field elements\n";
                return 1;
            }
        }
        if (get(in.data(), circuit, w.data(), 32) != 0) {
            std::cout << "refused\n" << std::flush;
            continue;
        }
        // Circom's witness order: the constant 1, then the main outputs. The main inputs need not
        // follow them: with --O2 the compiler may keep them out of the witness ("private inputs:
        // 68 (none belong to witness)" for the step circuit). Outputs read from the wrong place
        // could not equal the reference's step, so the test that reads them would fail.
        if (w[0] != 1) {
            std::cerr << "the witness does not start with 1\n";
            return 1;
        }
        for (size_t i = 0; i < n_out; i++) {
            std::cout << (i ? " " : "") << w[1 + i] % P;
        }
        std::cout << "\n" << std::flush;
    }
    return 0;
}
