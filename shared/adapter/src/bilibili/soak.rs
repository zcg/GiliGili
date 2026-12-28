use std::{num::NonZeroU64, sync::Arc};

use app_core::{NetworkPrefs, Remote, cache::ResponseCache, links::Bvid};
use reqwest::{ResponseBuilderExt, blocking::Response};
use serde_json::json;
use url::Url;

use super::{Api, network::HttpError};

#[derive(Clone, Copy)]
pub(super) enum Replay {
    Memory,
    Screenshots,
}

pub fn screenshots(prefs: &NetworkPrefs, cache: Arc<dyn ResponseCache>) -> impl Remote + use<> {
    let mut api = Api::with_network(prefs, cache, crate::MediaBudget::Standard);
    api.transport.replay = Some(Replay::Screenshots);
    api
}

pub fn connect(prefs: &NetworkPrefs, cache: Arc<dyn ResponseCache>) -> impl Remote + use<> {
    let mut api = Api::with_network(prefs, cache, crate::MediaBudget::Standard);
    api.transport.replay = Some(Replay::Memory);
    api
}

pub(super) fn response(url: &Url, replay: Replay) -> Result<(Response, Arc<[u8]>), HttpError> {
    let body: Arc<[u8]> = payload(url, replay).ok_or(HttpError::InvalidResponse)?.into();
    let response = http::Response::builder()
        .url(url.clone())
        .body(hyper::body::Bytes::from_owner(body.clone()))
        .map_err(|_| HttpError::InvalidResponse)?;
    Ok((response.into(), body))
}

fn payload(url: &Url, replay: Replay) -> Option<Vec<u8>> {
    let fixed = matches!(replay, Replay::Screenshots);
    let number = |key: &str| url.query_pairs().find(|(k, _)| k == key)?.1.parse::<u64>().ok();
    let data = match url.path() {
        "/x/v2/search/trending/ranking" | "/x/v2/search/recommend" if fixed => {
            let hot = [
                "海岸观测",
                "夏日旅行手记",
                "相机入门",
                "灯塔",
                "城市漫游",
                "古建筑",
                "三体",
                "星空摄影",
                "自然纪录片",
                "山海之间",
                "山野徒步",
                "海边的风",
                "铁路旅行",
                "读书会",
                "旧城新貌",
                "海浪声",
            ];
            let discovery = [
                "相机入门",
                "海岛露营",
                "日常速写",
                "天文望远镜",
                "城市漫游",
                "森林白噪音",
                "环湖骑行",
                "胶片冲洗",
                "微距摄影",
                "海洋生物",
            ];
            let words = if url.path().ends_with("recommend") {
                &discovery[..]
            } else {
                &hot[..]
            };
            let list = words
                .iter()
                .map(|keyword| json!({"keyword":keyword}))
                .collect::<Vec<_>>();
            json!({"list":list})
        }
        "/room/v3/area/getRoomList" if fixed => {
            let rooms = (1..=24)
                .map(|i| {
                    json!({
                        "roomid":i, "uid":i, "title":format!("海岸音乐会 · 机位 {i:02}"),
                        "uname":format!("观测员 {i:02}"), "area_name":"音乐",
                        "cover":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg"),
                        "online":120*i
                    })
                })
                .collect::<Vec<_>>();
            json!({"list":rooms,"count":24})
        }
        "/x/space/setting/app" if fixed => {
            json!({"privacy":{"fav_video":1,"bangumi":1,"coins_video":0,"likes_video":1,"disable_following":0}})
        }
        "/x/relation/blacks" if fixed => json!({"list":[],"total":0}),
        "/pbp/data" => return Some(br#"{"modules":[]}"#.to_vec()),
        "/x/web-interface/nav" => json!({"wbi_img": {
            "img_url": "https://i0.hdslb.com/0123456789abcdef0123456789abcdef.png",
            "sub_url": "https://i0.hdslb.com/abcdef0123456789abcdef0123456789.png"
        }}),
        "/x/web-interface/wbi/search/all/v2" if !fixed => json!({
            "result": [{
                "type":"video", "bvid":Bvid::from_aid(NonZeroU64::MIN)?.as_str(),
                "title":"海岸观测", "author":"观测员", "duration":"03:00"
            }]
        }),
        "/x/web-interface/wbi/index/top/feed/rcmd" => {
            let start = 1 + number("fresh_idx")? * 40;
            let cards = (start..start + 40)
                .map(|id| {
                    json!({
                        "aid": id, "cid": id, "title": format!("封面 {id}"),
                        "pic": format!("https://i0.hdslb.com/bfs/archive/{id}.jpg"),
                        "owner": {"mid": 1, "name": "测试"}, "duration": 3,
                    })
                })
                .collect::<Vec<_>>();
            json!({"item": cards})
        }
        path if path.starts_with("/bfs/archive/") => {
            let id = path.rsplit_once('/')?.1.split_once('.')?.0.parse::<u32>().ok()?;
            let pixels = image::RgbImage::from_fn(384, 216, |x, y| {
                if fixed {
                    let [r, g, b] =
                        [[32, 105, 124], [98, 74, 125], [156, 81, 52], [49, 95, 75]][id as usize % 4];
                    let slope = (x + id * 37) % 384;
                    let level = if y > 170 - slope / 6 {
                        0
                    } else if y > 95 + slope / 6 {
                        28
                    } else if (slope as i32 - 230).pow(2) + (y as i32 - 64).pow(2) < 900 {
                        117
                    } else {
                        65 - y / 4
                    };
                    return image::Rgb([r, g, b].map(|v: u32| (v + level).min(255) as u8));
                }
                image::Rgb([(x + id) as u8, (y + id / 256) as u8, (id + x + y) as u8])
            });
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                .encode_image(&pixels)
                .ok()?;
            return Some(bytes);
        }
        "/pgc/season/web/related/recommend" if fixed => {
            let seasons = (1..=6)
                .map(|i| {
                    json!({
                        "season_id": 26300+i, "title":format!("自然手记 · 第 {i} 季"),
                        "cover":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg"),
                        "subtitle": "全 12 话"
                    })
                })
                .collect::<Vec<_>>();
            json!({"season":seasons})
        }
        "/pgc/view/web/season" if fixed => {
            let episodes=(1..=12).map(|i|json!({
                "id":i,"aid":i,"cid":i,"title":i.to_string(),"long_title":format!("第 {i} 话 · 海岸线"),
                "cover":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg"),"duration":1440000
            })).collect::<Vec<_>>();
            let seasons = (1..=3)
                .map(|i| json!({"season_id":26280+i,"season_title":format!("第 {i} 季")}))
                .collect::<Vec<_>>();
            json!({"season_id":26281,"media_id":121,"title":"沿海旅行手记","type":1,"cover":"https://i0.hdslb.com/bfs/archive/6.jpg","seasons":seasons,"episodes":episodes})
        }
        "/xlive/app-interface/v2/index/feed" if fixed => {
            let rooms=(1..=24).map(|i|json!({"card_type":"small_card_v1","card_data":{"small_card_v1":{
                "roomid":i,"uid":i,"title":format!("沿海观测 · 机位 {i:02}"),"uname":format!("观测员 {i:02}"),
                "area_name":"自然","cover":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg"),"online":120*i
            }}})).collect::<Vec<_>>();
            json!({"card_list":rooms,"has_more":0})
        }
        "/x/web-interface/view" => {
            let id = NonZeroU64::new(number("aid")?)?;
            if fixed {
                json!({
                    "aid":id,"bvid":Bvid::from_aid(id)?.as_str(),"cid":id,
                    "title":"从潮汐到星空 · 海岸观测笔记（上）","duration":724,
                    "pic":"https://i0.hdslb.com/bfs/archive/7.jpg",
                    "owner":{"mid":1,"name":"海岸观测站","face":"https://i0.hdslb.com/bfs/archive/4.jpg"},
                    "stat":{"view":236789,"like":2531,"coin":423,"favorite":1802,"reply":128,"danmaku":73},
                    "pubdate":1640995200,"desc":"沿着海岸线，记录一天中光线、风向和潮汐的变化。",
                    "pages":[{"cid":id,"page":1,"part":"清晨与海","duration":724}]
                })
            } else {
                json!({
                    "aid": id, "bvid": Bvid::from_aid(id)?.as_str(), "cid": id,
                    "title": format!("视频 {id}"), "owner": {"name": "测试", "mid": 1},
                    "pages": [{"cid": id, "page": 1, "duration": 3}]
                })
            }
        }
        "/x/player/wbi/playurl" | "/x/player/playurl" => json!({
            "quality": 64, "format": "mp4", "timelength": 3000,
            "durl": [{"url": format!("https://media.invalid/{}.mp4", number("cid")?), "length": 3000}]
        }),
        "/x/v2/dm/web/view" => return Some(super::danmaku::sample_index()),
        "/x/v2/dm/web/seg.so" => return Some(super::danmaku::sample_segment(number("oid")?)),
        "/x/emote/package" | "/x/emote/user/panel/web" if fixed => {
            let emotes = (1..=24).map(|i|json!({"text":format!("[风景{i}]"),"url":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg")})).collect::<Vec<_>>();
            json!({"packages":[{"type":1,"text":"小黄脸","url":"https://i0.hdslb.com/bfs/archive/3.jpg","emote":emotes}]})
        }
        "/x/article/viewinfo" => json!({"title": "评论列表", "mid": 1}),
        "/x/v2/reply/wbi/main" => {
            let oid = number("oid")?;
            let replies = (1..=128)
                .map(|i| {
                    if fixed {
                        json!({
                            "rpid":i,"mid":i,"ctime":1640995200,
                            "member":{"mid":i.to_string(),"uname":format!("观测员 {i:02}"),"avatar":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg")},
                            "content":{"message":if i%2==0 {"这段海浪声很适合在傍晚听。"} else {"00:36 远处的灯塔刚好亮了，下一期会介绍潮汐的变化吗？"}}
                        })
                    } else {json!({
                        "rpid": i, "mid": 1, "ctime": 1700000000,
                        "member": {"mid": "1", "uname": "测试"},
                        "content": {"message": format!("评论 {oid} / {i}")}
                    })}
                })
                .collect::<Vec<_>>();
            json!({"cursor": {"all_count": replies.len(), "is_end": true}, "replies": replies})
        }
        "/x/polymer/web-dynamic/v1/feed/all" if fixed => {
            let items = (1..=8)
                .map(|i| {
                    let text = if i % 2 == 1 {
                        "清晨六点的潮汐，远处的灯塔在雾里。"
                    } else {
                        "今天整理完了海岸旅行的照片，下周一起看星星。"
                    };
                    json!({
                        "id_str":i.to_string(), "type":"DYNAMIC_TYPE_WORD",
                        "modules":{
                            "module_author":{
                                "mid":i, "name":format!("观测员 {i:02}"), "pub_ts":1640995200,
                                "face":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg")
                            },
                            "module_dynamic":{"desc":{"text":text}},
                            "module_stat":{"like":{"count":i*4},"comment":{"count":i},"forward":{"count":0}}
                        }
                    })
                })
                .collect::<Vec<_>>();
            json!({"items":items,"has_more":false})
        }
        "/x/polymer/web-dynamic/v1/portal" if fixed => {
            let items = (1..=8)
                .map(|i| {
                    json!({
                        "mid":i, "name":format!("观测员 {i:02}"),
                        "face":format!("https://i0.hdslb.com/bfs/archive/{i}.jpg")
                    })
                })
                .collect::<Vec<_>>();
            json!({"up_list":{"items":items,"has_more":false}})
        }
        "/x/polymer/web-dynamic/v1/feed/space" => {
            let uid = number("host_mid")?;
            let items = (1..=128)
                .map(|i| {
                    json!({
                        "id_str": i.to_string(), "type": "DYNAMIC_TYPE_WORD",
                        "modules": {
                            "module_author": {"mid": uid, "name": "测试", "pub_ts": 1700000000},
                            "module_dynamic": {"desc": {"text": format!("动态 {uid} / {i}")}}
                        }
                    })
                })
                .collect::<Vec<_>>();
            json!({"items": items, "has_more": false})
        }
        "/x/web-interface/archive/related" | "/x/tag/archive/tags" => json!([]),
        "/x/player/online/total" => json!({"total":"1"}),
        _ => json!({}),
    };
    serde_json::to_vec(&json!({"code": 0, "data": data})).ok()
}
