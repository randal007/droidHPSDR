DroidHPSDR server @VERSION@ for Linux
=====================================

Your Hermes Lite 2 from your phone, wherever you are. This program runs on a computer beside the radio and talks to
the DroidHPSDR app on the phone.

This is an early test version (alpha). Transmitting from the phone is switched off until you allow it.


What you need
-------------

- A 64-bit Intel or AMD computer with Linux from 2022 or newer: Ubuntu 22.04, Linux Mint 21, Debian 12, Fedora 36,
  Arch, or anything later. Not for a Raspberry Pi: there the server has to be built from the source code.
- The radio on a network cable, to your router or straight to the computer. Not over WiFi.
- The program "qrencode", which draws the code the phone scans:
      Ubuntu, Mint, Debian:   sudo apt install qrencode
      Fedora:                 sudo dnf install qrencode
      Arch:                   sudo pacman -S qrencode
- The DroidHPSDR app on the phone, the same version as this server.


Install
-------

Unpack the download, open a terminal in the folder and type:

      ./install.sh

No sudo: it is installed for you only, in your home folder. You can delete the unpacked folder afterwards.
To update later, do the same with the newer download. Your settings are kept.


Open it and pair the phone
--------------------------

1. Close any other program that uses the radio. Only one can have it at a time.
2. Open "DroidHPSDR server" from your applications menu. The server starts and its page opens in your browser.
   The very first start takes about 10 minutes: it works out the fastest way to do its sums on your computer. The page
   stays empty until that is done. Leave it running; from then on it starts at once.
3. On the phone: menu > Discovery > Remote > Scan a new key, and point the camera at the code on the page.
4. Press Connect on the phone.

On that page you also find:
- Receive only: on at first. Switch it off when the phone may transmit. The phone has its own "Transmit enabled"
  switch as well, and that one is off again after every connect.
- Highest drive and longest transmission: limits that hold whatever the phone asks for.
- Start by itself: the server starts when you log in.


If the phone can't connect
--------------------------

- At home the phone must be on the same network as the computer.
- Away from home, use a private network (a VPN) such as Tailscale on both the computer and the phone, then scan the
  code again. Never forward the port on your router: that would open your station to the whole internet.
- If this computer has a firewall, let port 50100 in (TCP and UDP), but only from your home network and your VPN.
  With ufw these two lines cover both TCP and UDP:
      sudo ufw allow from 192.168.1.0/24 to any port 50100
      sudo ufw allow in on tailscale0 to any port 50100
  Put your own home network in place of 192.168.1.0/24. "ip route" shows it, on a line like "192.168.1.0/24 dev ...".
  The second line is for Tailscale: leave it out if you don't use it, or put your VPN's network interface in it.
- To see what the server says:  journalctl --user -u droidhpsdr-server -e


A computer nobody logs in to
----------------------------

      systemctl --user enable --now droidhpsdr-server      starts it now and at every login
      sudo loginctl enable-linger $USER                    ...and when the computer starts, without a login
      ~/.local/bin/droidhpsdr-server --show-key            shows the code for the phone in the terminal


Remove it
---------

      ./install.sh --remove

Your settings stay. They are in two folders, which you can delete yourself:

      ~/.config/droidhpsdr-server          server.conf, the server's settings
      ~/.local/share/droidhpsdr-server     the pairing key, the radio's settings, logs


Licence and source code
-----------------------

Free software under the GNU General Public License, version 3 or later (COPYING). It comes without any warranty.
You are responsible for what your station transmits. The source code is at https://github.com/randal007/droidHPSDR
NOTICES.txt lists the other people's work inside.
