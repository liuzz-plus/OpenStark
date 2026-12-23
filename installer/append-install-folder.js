// 浏览选择文件夹后，若所选路径末尾不是 OpenStark，则自动追加 OpenStark 子文件夹。
var selected = Session.Property("_BrowseProperty");
if (selected && selected.length > 0) {
    var trimmed = selected.replace(/\+$/, "");
    if (!/\OpenStark$/i.test(trimmed)) {
        Session.Property("_BrowseProperty") = trimmed + "\OpenStark";
    }
}
