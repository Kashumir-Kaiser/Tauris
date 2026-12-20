# Tauris

A starter Python command-line project. It uses only the Python standard library.
Run these commands from the repository root with Python 3.12.

## Run the CLI

```sh
python3 -m tauris
python3 -m tauris Ada
python3 -m tauris --help
```

The optional name personalizes the greeting. For example, the second command
prints `Hello, Ada!`.

## Run the tests

```sh
python3 -m unittest discover -s tests -v
```

The CLI entry point lives in `tauris/__main__.py`. The tests invoke it as a
subprocess to check output and exit codes.
