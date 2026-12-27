use std::num::NonZeroU64;

use prost::Message;

use crate::bilibili::network::BODY_LIMIT;
use crate::bilibili::{accounts::Session, grpc, search::nonempty};

use super::{
    AV_PAGE_SIZE, ContentItem, ContentPage, ItemTarget, LinkTarget, RequestError, SpaceClient,
    entries::{image, published_at, video_metadata},
};

impl SpaceClient {
    pub(super) fn search_videos(
        &self,
        uid: NonZeroU64,
        keyword: &str,
        page: u64,
    ) -> Result<ContentPage, RequestError> {
        let request = ArchiveSearchRequest {
            keyword: keyword.into(),
            mid: uid.get(),
            page,
            size: AV_PAGE_SIZE,
        };
        let response: ArchiveSearchResult = grpc::android_rpc(
            &self.api.transport,
            "https://app.bilibili.com/bilibili.app.interface.v1.Space/SearchArchive",
            &request,
            self.session.as_ref().and_then(Session::access_key),
            BODY_LIMIT,
            || RequestError::Retryable("哔哩哔哩未返回投稿搜索结果。".into()),
            || RequestError::Retryable("哔哩哔哩返回了无法读取的投稿搜索结果。".into()),
        )?;
        let items = response
            .archives
            .into_iter()
            .filter_map(ArchiveSearchEntry::into_item)
            .collect();
        Ok(ContentPage::numbered(
            items,
            page,
            page.saturating_mul(AV_PAGE_SIZE) < response.total,
        ))
    }
}

#[derive(Message)]
struct ArchiveSearchRequest {
    #[prost(string, tag = "1")]
    keyword: String,
    #[prost(uint64, tag = "2")]
    mid: u64,
    #[prost(uint64, tag = "3")]
    page: u64,
    #[prost(uint64, tag = "4")]
    size: u64,
}

#[derive(Message)]
struct ArchiveSearchResult {
    #[prost(message, repeated, tag = "1")]
    archives: Vec<ArchiveSearchEntry>,
    #[prost(uint64, tag = "2")]
    total: u64,
}

#[derive(Message)]
struct ArchiveSearchEntry {
    #[prost(message, optional, tag = "1")]
    archive: Option<Archive>,
    #[prost(string, tag = "2")]
    uri: String,
}

impl ArchiveSearchEntry {
    fn into_item(self) -> Option<ContentItem> {
        let archive = self.archive?;
        let link =
            LinkTarget::parse(&self.uri).or_else(|| LinkTarget::parse(&format!("av{}", archive.aid)));
        Some(ContentItem {
            article_id: None,
            title: nonempty(&archive.title).unwrap_or(archive.title),
            description: nonempty(&archive.description).unwrap_or_default(),
            image: image(Some(archive.cover)),
            target: link.map_or(ItemTarget::None, ItemTarget::Link),
            video_metadata: video_metadata(
                None,
                archive.duration.and_then(|seconds| seconds.try_into().ok()),
                archive.stat.and_then(|stat| stat.views.try_into().ok()),
                published_at(archive.pubdate.and_then(|seconds| seconds.try_into().ok())),
            ),
        })
    }
}

#[derive(Message)]
struct Archive {
    #[prost(uint64, tag = "1")]
    aid: u64,
    #[prost(string, tag = "6")]
    cover: String,
    #[prost(string, tag = "7")]
    title: String,
    #[prost(int64, optional, tag = "8")]
    pubdate: Option<i64>,
    #[prost(string, tag = "10")]
    description: String,
    #[prost(int64, optional, tag = "16")]
    duration: Option<i64>,
    #[prost(message, optional, tag = "23")]
    stat: Option<ArchiveStat>,
}

#[derive(Message)]
struct ArchiveStat {
    #[prost(int32, tag = "2")]
    views: i32,
}
