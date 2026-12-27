# The image every project's sandbox container runs. Build it with
#
#     docker build -t librechat-sandbox server/sandbox
#
# and set SANDBOX_IMAGE=librechat-sandbox (the default).
FROM docker.io/nixos/nix:2.31.2

ARG NIXPKGS=github:NixOS/nixpkgs/1e69be93f90631933f1b6cb823bc985c152d2575

RUN nix --extra-experimental-features 'nix-command flakes' profile add \
        --profile /nix/var/nix/profiles/sandbox --impure --expr " \
        let pkgs = (builtins.getFlake \"${NIXPKGS}\").legacyPackages.\${builtins.currentSystem}; \
        in pkgs.buildEnv { \
          name = \"sandbox-tools\"; \
          paths = [ \
            (pkgs.python3.withPackages (ps: [ ps.pip ps.openpyxl ps.python-docx ps.python-pptx ps.pymupdf ps.pydantic ps.httpx ])) \
            pkgs.poppler-utils \
          ]; \
        }" \
    && mkdir -p /home/agent /usr/local/bin /tmp \
    && chown 1000:1000 /home/agent \
    && chmod 1777 /tmp \
    && rm -rf /root/.cache/nix \
    && nix-store --gc \
    && ls / > /dev/null \
    && grep --version > /dev/null \
    && find --version > /dev/null

COPY doc/doc.py doc/test_doc.py /opt/doc/
RUN printf '#!/bin/sh\nexec /nix/var/nix/profiles/sandbox/bin/python3 /opt/doc/doc.py "$@"\n' > /usr/local/bin/doc \
    && chmod 755 /usr/local/bin/doc \
    && cd /opt/doc \
    && PATH=/nix/var/nix/profiles/sandbox/bin:$PATH python3 -m unittest -v test_doc \
    && rm -rf /opt/doc/__pycache__ /opt/doc/test_doc.py \
    && /nix/var/nix/profiles/sandbox/bin/python3 -m venv --system-site-packages /home/agent/.venv \
    && chown -R 1000:1000 /home/agent

# The SDK harnesses use to report to their run (/api/harness-runs); harnesses `import harness`.
COPY harness-sdk/harness.py harness-sdk/test_harness.py /opt/harness-sdk/
RUN cd /opt/harness-sdk \
    && /nix/var/nix/profiles/sandbox/bin/python3 -m unittest -v test_harness \
    && rm -rf /opt/harness-sdk/__pycache__ /opt/harness-sdk/test_harness.py

ENV PATH=/home/agent/.venv/bin:/usr/local/bin:/nix/var/nix/profiles/sandbox/bin:/root/.nix-profile/bin:/nix/var/nix/profiles/default/bin:/nix/var/nix/profiles/default/sbin \
    HOME=/home/agent \
    PYTHONPATH=/opt/harness-sdk \
    HTTP_PROXY=http://sandbox-proxy:3128 \
    HTTPS_PROXY=http://sandbox-proxy:3128 \
    http_proxy=http://sandbox-proxy:3128 \
    https_proxy=http://sandbox-proxy:3128

USER 1000:1000
WORKDIR /workspace
CMD ["sleep", "infinity"]
