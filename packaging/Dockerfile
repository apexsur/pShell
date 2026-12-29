# The systems the packages are built and tried on, at fixed versions. packaging/in.sh runs commands in them, and
# Dependabot proposes newer ones. Every night CI also tries the newest: see NEWEST in packaging/in.sh.
# An old Debian builds the programs of the Debian and Fedora packages, so that newer systems can run them too.
FROM rust:1.101-bookworm@sha256:2c873f08f668851095c2df73442a1a3097ba696d5a3ad46b05b52b69cf6b2e19 AS program
FROM debian:trixie@sha256:db311a288aef4e4e0a3c2c1de9a948150774c7a16ac449fc117c899faff8902c AS debian
FROM fedora:latest@sha256:a7d72ba2745b100a3351087472e5ee7b2450af7cf331e7673007e3817612839c AS fedora
FROM archlinux:base-devel@sha256:b24d40a3edadc14246e3a45f250e92e4f3b64a2ba56d0ba9af91e22e3f5f9dd8 AS arch
FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS alpine
