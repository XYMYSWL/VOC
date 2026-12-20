# VOC 服务器的 Docker 镜像（第 98-109 项）。服务端是静态编译的，镜像里只有这一个文件。
# 由 .github/workflows/docker.yml 在发版后自动构建（amd64 / arm64），推到 ghcr.io/xymyswl/voc-server。
#
#   docker run -d --name voc --restart unless-stopped --network host -v voc-data:/data ghcr.io/xymyswl/voc-server
#   docker exec voc /voc-server gen-code --note 小明 --codes /data/voc-codes.json
#
# 不用 host 网络时映射端口：-p 7878:7878/tcp -p 7878:7878/udp -p 7879:7879/udp
# （P2P 打洞和 NAT 探测要服务器看到客户端的真实地址，host 网络最省事）
FROM scratch
ARG TARGETARCH
COPY ${TARGETARCH}/voc-server /voc-server
VOLUME /data
WORKDIR /data
EXPOSE 7878/tcp 7878/udp 7879/udp
ENTRYPOINT ["/voc-server", "--codes", "/data/voc-codes.json"]
