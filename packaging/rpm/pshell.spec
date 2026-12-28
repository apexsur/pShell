# Built by packaging/build-rpm.sh, which compiles the program first.
Name:           pshell
Version:        %{version_}
Release:        1
Summary:        Android-style Material 3 shell for Linux phones and tablets
License:        AGPL-3.0-or-later AND GPL-3.0-only AND Apache-2.0 AND CC0-1.0 AND MIT AND BSD-2-Clause AND BSD-3-Clause AND Zlib AND Unicode-3.0 AND MPL-2.0 AND HPND-sell-variant AND LicenseRef-Fedora-Public-Domain
URL:            https://github.com/apexsur/pShell
# Its name until 26.12.6.
Obsoletes:      pshellmaterial < %{version}-%{release}
Provides:       pshellmaterial = %{version}-%{release}
Requires:       hicolor-icon-theme
Requires:       dbus-daemon
Requires:       (rsms-inter-fonts or google-noto-sans-fonts or dejavu-sans-fonts)
Recommends:     (arara or poopterm)
# Drawing on the graphics chip. The program looks for them when it starts.
Recommends:     libglvnd-egl
Recommends:     libglvnd-gles
Recommends:     mesa-libEGL
Recommends:     mesa-libgbm
Recommends:     mesa-dri-drivers
Recommends:     NetworkManager
Recommends:     google-noto-color-emoji-fonts
Recommends:     pulseaudio-utils
Recommends:     ModemManager
Recommends:     greetd
Recommends:     fprintd
Recommends:     qt6ct
Recommends:     xdg-desktop-portal-gtk
# Asked before Music may be shown over USB.
Suggests:       polkit
Suggests:       waydroid
Suggests:       mpv

%global debug_package %{nil}
%global __strip /bin/true

%description
Home screen, app drawer, quick settings, recent apps, lock screen, on-screen
keyboard, phone, messages and other apps of its own, for touchscreens. It
draws with the display hardware or the graphics chip where it can, needs
neither, and gives GTK and Qt apps the same colours.

%install
cd %{here}
DESTDIR=%{buildroot} PREFIX=%{_prefix} SYSCONFDIR=%{_sysconfdir} PAM=system-auth LICENCES=share/licenses/%{name} packaging/install.sh

%files
%license %{_licensedir}/%{name}
%{_bindir}/%{name}
%{_bindir}/%{name}-session
%{_bindir}/pshellmaterial
%{_bindir}/pshellmaterial-session
%{_datadir}/%{name}
%{_datadir}/wayland-sessions/%{name}.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{name}.svg
%dir %{_datadir}/xdg-desktop-portal
%dir %{_datadir}/xdg-desktop-portal/portals
%{_datadir}/xdg-desktop-portal/%{name}-portals.conf
%{_datadir}/xdg-desktop-portal/portals/%{name}.portal
%{_datadir}/doc/%{name}
%{_prefix}/lib/udev/rules.d/90-%{name}.rules
%{_prefix}/lib/%{name}
%{_prefix}/lib/systemd/system/%{name}-usb.service
%{_datadir}/dbus-1/system-services/io.github.apexsur.pShell.Usb.service
%{_datadir}/dbus-1/system.d/io.github.apexsur.pShell.Usb.conf
%{_datadir}/polkit-1/actions/io.github.apexsur.pshell.usb.policy
%config(noreplace) %{_sysconfdir}/pam.d/%{name}
