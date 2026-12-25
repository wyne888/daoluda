(source, original) => {
    const page = new DOMParser().parseFromString(
        '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'">' + source, "text/html"
    );
    const text = selector => page.querySelector(selector)?.textContent.trim() || "";
    const title = text("#activity-name") || page.querySelector('meta[property="og:title"]')?.content;
    const body = page.querySelector("#js_content");
    if (!title || !body || (!body.textContent.trim() && !body.querySelector("img"))) {
        return {error: "未读到文章正文，请在微信里确认文章公开可读，再复制文章链接。"};
    }
    const byline = [text("#js_name"), text("#js_author_name") || page.querySelector('meta[name="author"]')?.content];
    let date = text("#publish_time") || source.match(/\bcreate_time\s*:\s*['"](\d{4}-\d\d-\d\d(?: \d\d:\d\d)?)/)?.[1];
    if (!date) {
        const seconds = source.match(/\bvar\s+ct\s*=\s*["'](\d{10})["']/)?.[1];
        if (seconds) date = new Date((Number(seconds) + 28800) * 1000).toISOString().slice(0, 16).replace("T", " ");
    }
    const meta = [...new Set([...byline, date].filter(Boolean))].join("　");
    document.documentElement.lang = "zh-CN";
    const charset = document.createElement("meta");
    charset.charSet = "utf-8";
    document.head.replaceChildren(charset);
    for (const [name, content] of [["viewport", "width=device-width,initial-scale=1"], ["referrer", "no-referrer"]]) {
        const field = document.createElement("meta");
        field.name = name;
        field.content = content;
        document.head.append(field);
    }
    document.title = title;
    const style = document.createElement("style");
    style.textContent = `
        * {box-sizing:border-box}
        body {color:#202326;background:white;margin:0 auto;max-width:760px;padding:36px 22px 64px;
              font:16px/1.8 "Microsoft YaHei","PingFang SC",sans-serif;overflow-wrap:anywhere}
        header {border-bottom:1px solid #e1e5e6;margin-bottom:24px;padding-bottom:18px}
        header h1 {font-size:26px;line-height:1.4;margin:0 0 10px}
        header div {color:#606974;font-size:14px}
        a {color:#285e8e;text-underline-offset:3px}
        p {margin:0 0 .8em}
        h1,h2,h3,h4,h5,h6 {break-after:avoid}
        img {max-width:100%!important;height:auto!important;vertical-align:middle;break-inside:avoid}
        table {width:100%;max-width:100%!important;border-collapse:collapse}
        th,td {border:1px solid #c9cfd3;padding:5px;vertical-align:top}
        pre {white-space:pre-wrap;background:#f5f6f7;padding:12px}
        blockquote {margin:12px 0;border-left:3px solid #ccc;padding-left:1em}
        article>* {max-width:100%}
        @media (max-width:560px) {
            body {padding:22px 16px 40px}
            header h1 {font-size:23px}
            article :is(div,section,p,span) {max-width:100%}
        }
        @page {
            size:A4;margin:14mm;
            @bottom-center {content:counter(page) " / " counter(pages);font:9pt sans-serif;color:#6a737c}
        }
        @media print {
            body {padding:0;max-width:none;print-color-adjust:exact}
            img {max-height:255mm;object-fit:contain}
            tr,p:has(img) {break-inside:avoid}
            p:has(+p img) {break-after:avoid}
        }
    `;
    document.head.append(style);
    const header = document.createElement("header");
    const heading = document.createElement("h1");
    heading.textContent = title;
    const info = document.createElement("div");
    function originalLink(label) {
        const a = document.createElement("a");
        a.href = original;
        a.textContent = label;
        return a;
    }
    info.append(meta ? meta + "　" : "", originalLink("查看原文"));
    header.append(heading, info);
    const article = document.createElement("article");
    const tags = new Set("p div section span br hr b strong i em s u del mark sub sup small h1 h2 h3 h4 h5 h6 pre code blockquote ul ol li table thead tbody tfoot tr th td caption figure figcaption a img ruby rt".split(" "));
    const styles = new Set("color background-color text-align text-indent font-weight font-style font-size line-height letter-spacing text-decoration vertical-align margin margin-left margin-right margin-top margin-bottom padding padding-top padding-bottom padding-left padding-right border border-color border-radius border-left border-right border-top border-bottom display align-items justify-content width background-size background-position background-repeat list-style-type".split(" "));
    const assets = new Map();
    function asset(src, apply) {
        let url;
        try { if (src) url = new URL(src, original); } catch {}
        if (!url || !/^https?:$/.test(url.protocol) || url.username || url.password || url.port ||
            !/(^|\.)(qpic\.cn|qlogo\.cn|weixin\.qq\.com|gtimg\.com)$/.test(url.hostname)) {
            throw new Error("正文有无法保存的图片地址，请在微信中检查图片后重试。");
        }
        url.protocol = "https:";
        if (!assets.has(url.href)) assets.set(url.href, []);
        assets.get(url.href).push(apply);
    }
    function copy(node, parent) {
        if (node.nodeType === 3) return parent.append(node.data);
        if (node.nodeType !== 1) return;
        const tag = node.localName;
        if (["script","style","template","noscript","object","embed","form","link","meta","mp-style-type"].includes(tag)) return;
        if (/^(iframe|video|audio|mp-video|mpvoice|mp-common-videosnap|mp-common-mpaudio|mp-music|qqmusic)$/.test(tag)) {
            parent.append(originalLink("在原文中播放音视频"));
            return;
        }
        if (tag === "mp-common-profile") {
            if (node.dataset.nickname && !byline.includes(node.dataset.nickname)) parent.append(node.dataset.nickname);
            return;
        }
        if (!tags.has(tag)) {
            for (const child of node.childNodes) copy(child, parent);
            return;
        }
        const el = document.createElement(tag);
        for (const key of node.style) {
            const val = node.style.getPropertyValue(key);
            if (styles.has(key) && !/url\(|var\(/i.test(val) && val !== "none") el.style.setProperty(key, val);
        }
        const bg = node.style.backgroundImage.match(/^url\("(.+)"\)$/);
        if (bg) asset(bg[1], data => { el.style.backgroundImage = 'url("' + data + '")'; });
        if (tag === "img") {
            el.alt = node.getAttribute("alt") || "";
            asset(node.dataset.src || node.getAttribute("src"), data => { el.src = data; });
        } else if (tag === "a") {
            const href = node.getAttribute("href");
            if (href) {
                try {
                    const url = new URL(href, original);
                    if (/^https?:$/.test(url.protocol)) el.href = url.href;
                } catch {}
            }
        } else if (tag === "td" || tag === "th") {
            el.colSpan = node.colSpan;
            el.rowSpan = node.rowSpan;
        } else if (tag === "ol") {
            el.start = node.start;
        }
        for (const child of node.childNodes) copy(child, el);
        parent.append(el);
    }
    try {
        for (const node of body.childNodes) copy(node, article);
    } catch (e) {
        return {error: e.message};
    }
    if (!article.textContent.trim() && !assets.size) return {error: "文章没有可导出的正文，请检查链接。"};
    document.body.replaceChildren(header, article);
    const state = window.articleProgress = {title, total: assets.size, done: 0, ready: false};
    const queue = Array.from(assets);
    async function embed(url, receivers) {
        const response = await fetch(url, {credentials:"omit", redirect:"error", signal:AbortSignal.timeout(20000)});
        if (!response.ok) throw new Error();
        const blob = await response.blob();
        if (!/^image\/(jpeg|png|gif|webp|avif|bmp)$/i.test(blob.type)) throw new Error();
        const data = await new Promise((resolve,reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(reader.result);
            reader.onerror = reject;
            reader.readAsDataURL(blob);
        });
        const check = new Image();
        check.src = data;
        await check.decode();
        for (const apply of receivers) apply(data);
    }
    async function worker() {
        while (queue.length && !state.error) {
            const [url, receivers] = queue.shift();
            try {
                await embed(url, receivers);
            } catch {
                await embed(url, receivers);
            }
            state.done++;
        }
    }
    window.embedArticleImages = () => Promise.all(Array.from({length:4}, worker)).then(async () => {
        await Promise.all(Array.from(document.images, image => image.decode()));
        await document.fonts.ready;
        const policy = document.createElement("meta");
        policy.httpEquiv = "Content-Security-Policy";
        policy.content = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
        document.head.prepend(policy);
        state.ready = true;
    }).catch(() => {state.error = "有配图未能下载，文章尚未导出。请检查网络后重试。";});
    return state;
}
