# fish completion for xepayd (the XEPAY node)
#
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
#
# Install: copy to ~/.config/fish/completions/xepayd.fish
# (or /usr/share/fish/vendor_completions.d/xepayd.fish for all users).

complete -c xepayd -f
complete -c xepayd -o testnet -d 'use the test network'
complete -c xepayd -o regtest -d 'use the regression test network'
complete -c xepayd -o daemon -d 'run the node in the background'
complete -c xepayd -o printtoconsole -d 'print the log to the console'
complete -c xepayd -o reindex -d 'rebuild the state database from the block files'
complete -c xepayd -o addrindex -d 'keep the address index'
complete -c xepayd -o version -d 'print the version'
complete -c xepayd -o help -d 'print the options'
complete -c xepayd -o datadir= -r -a '(__fish_complete_directories)' -d 'data directory'
complete -c xepayd -o conf= -r -F -d 'configuration file'
complete -c xepayd -o pid= -r -F -d 'PID file'
complete -c xepayd -o rpcport= -x -d 'RPC port'
complete -c xepayd -o rpcbind= -x -d 'RPC address'
complete -c xepayd -o rpcuser= -x -d 'RPC user'
complete -c xepayd -o rpcpassword= -x -d 'RPC password'
complete -c xepayd -o rpcmaxconnections= -x -d 'RPC connections at the same time'
complete -c xepayd -o port= -x -d 'P2P port'
complete -c xepayd -o bind= -x -d 'P2P listen address'
complete -c xepayd -o listen= -x -d 'P2P listen address'
complete -c xepayd -o addnode= -x -d 'node to connect to'
complete -c xepayd -o bootstrap= -x -d 'bootstrap node'
complete -c xepayd -o miningaddress= -x -d 'default mining address'
