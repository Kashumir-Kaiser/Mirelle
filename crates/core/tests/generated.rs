//! Independent slow specifications. Run 512 cases on each change and 10,000
//! in qualification. A fixed seed is set by scripts/qa/check.sh.
#![cfg(not(miri))]
use mirelle_core::{
    pages::{extract, split},
    plan::move_row,
    state::{Event, Gate, Phase, Ticket},
    *,
};
use proptest::{collection::vec, prelude::*};

fn entry(row: usize, source: u8) -> Entry {
    Entry {
        row: row as u64,
        source: u64::from(source),
        document: Document::Pdf {
            pages: (u32::from(source) % 8) + 1,
            tagged: false,
        },
    }
}
fn expand(rows: &[Entry], output: &Output) -> Vec<(u64, u32)> {
    let Recipe::Assemble(spans) = &output.recipe else {
        panic!("expected assembly")
    };
    let mut out = Vec::new();
    for s in spans {
        let src = rows[s.slot as usize].source;
        for page in s.first..=s.last {
            out.push((src, page));
        }
    }
    out
}
fn state_reference(phase: Phase, compare: bool, e: Event) -> Option<Phase> {
    // A state-indexed table independent of the production event matcher.
    use Phase::*;
    let idx = match e {
        Event::Validated => 0,
        Event::Approve => 1,
        Event::BeginSave => 2,
        Event::Collision => 3,
        Event::Saved => 4,
        Event::Cancel => 5,
        Event::Fail => 6,
    };
    let transitions = match phase {
        Running => [
            Some(if compare { Comparing } else { Ready }),
            None,
            None,
            None,
            None,
            Some(Cancelled),
            Some(Failed),
        ],
        Comparing => [
            None,
            Some(Ready),
            None,
            None,
            None,
            Some(Cancelled),
            Some(Failed),
        ],
        Ready => [
            None,
            None,
            Some(Committing),
            None,
            None,
            Some(Cancelled),
            Some(Failed),
        ],
        Committing => [
            None,
            None,
            None,
            Some(Comparing),
            Some(Complete),
            None,
            Some(Failed),
        ],
        Complete | Cancelled | Failed => [None; 7],
    };
    transitions[idx]
}

proptest! {
    #![proptest_config(ProptestConfig{cases:std::env::var("PROPTEST_CASES").ok().and_then(|s|s.parse().ok()).unwrap_or(512),..ProptestConfig::default()})]
    #[test]
    fn v01_move_repeats_and_removal(sources in vec(0u8..40,1..=100),changes in vec((any::<u8>(),any::<u8>(),0..6u8),1..=24)){
        let mut rows=sources.iter().enumerate().map(|(i,s)|entry(i,*s)).collect::<Vec<_>>();
        let mut reference=rows.clone();
        for (a,b,op) in changes{
            let n=rows.len();if n==0{break}
            let from=usize::from(a)%n;let to=usize::from(b)%n;
            if op==5{
                reference.remove(from);rows.remove(from);
            }else{
                let item=reference.remove(from);reference.insert(to,item);
                prop_assert_eq!(move_row(&mut rows,from,to),from!=to);
            }
            prop_assert_eq!(&rows,&reference);
            if rows.len()>=2{
                let plan=Plan::build(&rows,&Action::Merge).unwrap();
                let pages=reference.iter().flat_map(|e|(1..=e.document.page_count()).map(move |p|(e.source,p))).collect::<Vec<_>>();
                prop_assert_eq!(expand(&rows,&plan.outputs[0]),pages);
                let unique=reference.iter().map(|e|e.source).collect::<std::collections::BTreeSet<_>>();
                prop_assert_eq!(plan.repeated_source,unique.len()!=reference.len());
                prop_assert_eq!(plan.outputs[0].recipe.slots().len(), unique.len());
            }
        }
    }
    #[test]
    fn v01_all_pages_once_after_split(n in 2..=1000u32,values in vec(any::<u32>(),1..100)){
        let mut cuts=values.into_iter().map(|v|1+v%(n-1)).collect::<Vec<_>>();
        cuts.sort_unstable();cuts.dedup();cuts.reverse();
        let spans=split(&cuts,n).unwrap();
        prop_assert_eq!(spans.len(),cuts.len()+1);
        prop_assert_eq!(spans.iter().flat_map(|s|s.first..=s.last).collect::<Vec<_>>(),(1..=n).collect::<Vec<_>>());
    }
    #[test]
    fn v02_grammar_roundtrip(parts in vec((1..=80u32,1..=80u32,any::<bool>()),1..=45),at in any::<usize>()){
        let mut tokens=Vec::new();let mut reference=vec![];
        for (a,b,single) in parts{
            if single{tokens.push(format!(" {a:03} "));reference.push(a);}
            else{tokens.push(format!(" {:03} - {:03} ",a.min(b),a.max(b)));reference.extend(a.min(b)..=a.max(b));}
        }
        let selection=extract(&tokens.join(","),80).unwrap();
        let normalized=selection.spans.iter().map(|s|s.range()).collect::<Vec<_>>().join(",");
        prop_assert_eq!(extract(&normalized,80).unwrap(),selection_copy(&selection));
        let actual=selection.spans.iter().flat_map(|s|s.first..=s.last).collect::<Vec<_>>();
        prop_assert_eq!(&actual,&reference);
        let unique=reference.iter().collect::<std::collections::BTreeSet<_>>();
        prop_assert_eq!(selection.repeated_page.is_some(),unique.len()<reference.len());
        let i=at%tokens.len();tokens.insert(i,"0".into());
        prop_assert_eq!(extract(&tokens.join(","),80).unwrap_err().token,i+1);
    }
    #[test]
    fn v02_events_and_stale_ids(compare in any::<bool>(),ops in vec((0u8..7,0u8..3,any::<bool>()),1..=64)){
        let ids=[Ticket{job:41,revision:1},Ticket{job:42,revision:2},Ticket{job:43,revision:3}];
        let mut gate=Gate::new(ids[0],compare);let mut active=0;
        let mut state=Phase::Running;
        for (op,id,retry) in ops{
            if retry&&matches!(state,Phase::Complete|Phase::Cancelled|Phase::Failed)&&active<2{
                active+=1;gate=Gate::new(ids[active],compare);state=Phase::Running;
            }
            let event=[Event::Validated,Event::Approve,Event::BeginSave,Event::Collision,Event::Saved,Event::Cancel,Event::Fail][op as usize];
            let expected=if active==id as usize{state_reference(state,compare,event)}else{None};
            prop_assert_eq!(gate.apply(ids[id as usize],event),expected.is_some());
            if let Some(next)=expected{state=next;}
            prop_assert_eq!(gate.phase(),state);
        }
    }
    #[test]
    fn v03_sizes(w in 0u32..18_000,h in 0u32..18_000,stride in 0u32..80_000,channels in 0u32..6,bytes in 0usize..(1<<30)){
        let len=u128::from(h)*u128::from(stride);
        let valid=w!=0&&w<=16384&&h!=0&&h<=16384&&u128::from(w)*u128::from(h)<=32_000_000&&
            (1..=4).contains(&channels)&&u128::from(w)*u128::from(channels)<=u128::from(stride)&&
            len<=bytes as u128&&len<=JOB_MEMORY as u128;
        prop_assert_eq!(checked_buffer(w,h,stride,channels,bytes).ok(),valid.then_some(len as usize));
    }
}

fn selection_copy(s: &pages::Selection) -> pages::Selection {
    pages::Selection {
        spans: s.spans.clone(),
        total: s.total,
        repeated_page: s.repeated_page,
    }
}

proptest! {
    /// A queued message may arrive while a delayed drawing is still fresh.
    /// Vary dispatch lateness independently of the time the renderer takes.
    #[test]
    fn b06_late_callbacks_keep_pacing_and_skip_expired_drawings(
        which in 0usize..3,
        delays in vec((0u64..350, 0u64..180), 8),
    ) {
        use mirelle_core::motion::{Player, Pose};
        let pose = [Pose::Look, Pose::Turn, Pose::Saved][which];
        let mut player = Player::default();
        let start = 1_000;
        player.play(pose, start, true);
        let id = player.timer().unwrap();
        let mut previous = 0;
        let mut now = start;
        for (dispatch, render) in delays {
            if player.timer().is_none() {
                break;
            }
            let finished = now + render;
            player.submitted(finished);
            let before = player.drawing();
            prop_assert!(!player.tick(id, finished + 34));
            prop_assert_eq!(player.drawing(), before);
            let (token, delay) = player.next_timer(finished + 34).unwrap();
            prop_assert_eq!(token, id);
            prop_assert!((1..=100).contains(&delay));
            now = finished + 34 + u64::from(delay) + dispatch;
            let changed = player.tick(id, now);
            let index = (now - start) / 100;
            let next = if index >= u64::from(pose.frames()-1) {
                pose.still()
            } else {
                (pose, index as u8)
            };
            prop_assert_eq!(player.drawing(), next);
            prop_assert_eq!(changed, before != next);
            prop_assert!(index > previous);
            previous = index;
        }
        prop_assert_eq!(player.next_timer(now), None);
        prop_assert_eq!(player.drawing(), pose.still());
    }
}
