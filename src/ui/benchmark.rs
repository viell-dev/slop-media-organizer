use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{gio, glib, prelude::*, subclass::prelude::ObjectSubclassIsExt};
use slop_media_organizer::{
    grid::Grid,
    synthetic::{self, FIELDS, Synthetic},
};

use super::{
    canvas::{DEFAULT_WIDTH, ROW_HEIGHT},
    viewport,
};

const WARMUP: u32 = 12;
const STEPS: u32 = 180;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Benchmark {
    Snapshot,
    ColumnView,
}

pub(crate) fn run(app: &gtk::Application, rows: u32, kind: Benchmark, passed: &Rc<Cell<bool>>) {
    let start = Instant::now();
    let (body, adjustment, paint_sample) = match kind {
        Benchmark::Snapshot => {
            let (body, canvas) = viewport(Grid::new(Box::new(Synthetic::new(rows))));
            (
                body.upcast::<gtk::Widget>(),
                canvas.vertical_adjustment().clone(),
                Some(canvas.track_paint()),
            )
        }
        Benchmark::ColumnView => {
            let scrolled = column_view(rows);
            (scrolled.clone().upcast(), scrolled.vadjustment(), None)
        }
    };
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Tag Grid Benchmark")
        .default_width(1180)
        .default_height(720)
        .resizable(false)
        .child(&body)
        .build();
    let display = gtk::prelude::WidgetExt::display(&window);
    let measurements = Measurements::default();
    let stats = RefCell::new(Vec::new());
    let passed = Rc::clone(passed);
    let bailout = glib::timeout_add_local_once(Duration::from_secs(30), {
        let app = app.clone();
        move || {
            eprintln!("Benchmark timed out");
            app.quit();
        }
    });
    let bailout = Cell::new(Some(bailout));

    body.add_tick_callback(glib::clone!(
        #[weak]
        app,
        #[weak]
        window,
        #[upgrade_or]
        glib::ControlFlow::Break,
        move |body, clock| {
            let done = measurements.step(clock, &adjustment, rows);
            if let Some(sample) = &paint_sample {
                stats.borrow_mut().push(sample.get());
            }
            if done {
                if let Some(bailout) = bailout.take() {
                    bailout.remove();
                }
                let samples = stats.borrow();
                let max_painted = samples.iter().map(|&(_, cells)| cells).max().unwrap_or(0);
                let last = samples.last().copied().unwrap_or_default();
                let labels = count_labels(body);
                let max_rows = usize::try_from(body.height() / ROW_HEIGHT + 2).unwrap_or_default();
                let bounded = max_painted > 0 && max_painted <= max_rows * FIELDS.len()
                    && last.0 >= rows.saturating_sub(u32::try_from(max_rows).unwrap_or_default())
                    && labels == 0;
                let reached_end = adjustment.value() >= adjustment.upper() - adjustment.page_size() - 1.0;
                let ok = reached_end && (paint_sample.is_some() && bounded || paint_sample.is_none() && labels > 0);
                let scale = window.surface().map_or(0.0, |surface| surface.scale());
                println!(
                    "{kind:?} {rows}×{} GTK {}.{}.{} backend={} scale={scale:.3} size={}×{} elapsed={:.2}s",
                    FIELDS.len(), gtk::major_version(), gtk::minor_version(), gtk::micro_version(),
                    display.type_().name(), body.width(), body.height(), start.elapsed().as_secs_f64()
                );
                measurements.report();
                println!(
                    "max_painted={max_painted} final_first_row={} resident_labels={labels} end={reached_end} {}",
                    last.0, memory()
                );
                if !ok {
                    eprintln!("Benchmark failed viewport and reachability assertions");
                }
                passed.set(ok);
                app.quit();
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        }
    ));
    window.present();
}

#[derive(Default)]
struct Measurements {
    tick: Cell<u32>,
    last_time: Cell<i64>,
    intervals: RefCell<Vec<i64>>,
}

impl Measurements {
    fn step(&self, clock: &gtk::gdk::FrameClock, adjustment: &gtk::Adjustment, rows: u32) -> bool {
        let tick = self.tick.get();
        self.tick.set(tick + 1);
        let now = clock.frame_time();
        let delta = now - self.last_time.replace(now);
        if tick > WARMUP && tick <= WARMUP + STEPS {
            self.intervals.borrow_mut().push(delta);
        }
        if (WARMUP..WARMUP + STEPS).contains(&tick) {
            // Advance three nominal rows per tick. The last jump exercises the tail separately.
            let fraction = (f64::from(tick - WARMUP + 1) * 3.0 / f64::from(rows)).min(1.0);
            adjustment.set_value((adjustment.upper() - adjustment.page_size()) * fraction);
        } else if tick == WARMUP + STEPS {
            adjustment.set_value(adjustment.upper());
        }
        tick >= WARMUP + STEPS + 6
    }

    fn report(&self) {
        let mut intervals = self.intervals.borrow_mut();
        intervals.sort_unstable();
        let quantile = |percent: usize| {
            let micros = intervals[(intervals.len() - 1) * percent / 100];
            Duration::from_micros(u64::try_from(micros).unwrap_or_default()).as_secs_f64() * 1_000.0
        };
        println!(
            "frames={} interval_ms p50={:.2} p95={:.2} p99={:.2} max={:.2}",
            intervals.len(),
            quantile(50),
            quantile(95),
            quantile(99),
            quantile(100),
        );
    }
}

fn column_view(rows: u32) -> gtk::ScrolledWindow {
    let model: SyntheticList = glib::Object::new();
    model.imp().rows.set(rows);
    let selection = gtk::MultiSelection::new(Some(model));
    let view = gtk::ColumnView::new(Some(selection));
    view.set_show_row_separators(true);
    view.set_show_column_separators(true);
    for (field, name) in FIELDS.iter().enumerate() {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, object| {
            let item = object
                .downcast_ref::<gtk::ListItem>()
                .expect("a column list item");
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .height_request(ROW_HEIGHT)
                .build();
            item.set_child(Some(&label));
        });
        factory.connect_bind(move |_, object| {
            let item = object
                .downcast_ref::<gtk::ListItem>()
                .expect("a column list item");
            let label = item
                .child()
                .and_downcast::<gtk::Label>()
                .expect("the setup label");
            label.set_label(&synthetic::text(item.position(), field));
        });
        let column = gtk::ColumnViewColumn::new(Some(name), Some(factory));
        column.set_fixed_width(DEFAULT_WIDTH);
        view.append_column(&column);
    }
    gtk::ScrolledWindow::builder().child(&view).build()
}

fn count_labels(widget: &gtk::Widget) -> usize {
    let mut count = usize::from(widget.is::<gtk::Label>());
    let mut child = widget.first_child();
    while let Some(widget) = child {
        count += count_labels(&widget);
        child = widget.next_sibling();
    }
    count
}

fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .filter(|line| line.starts_with("VmRSS:") || line.starts_with("VmHWM:"))
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(", ")
}

mod synthetic_list {
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };

    use gtk::{gio, glib, prelude::*, subclass::prelude::*};

    #[derive(Default)]
    pub struct SyntheticList {
        pub rows: Cell<u32>,
        items: RefCell<HashMap<u32, glib::WeakRef<gtk::StringObject>>>,
        misses: Cell<u16>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SyntheticList {
        const NAME: &'static str = "SlopSyntheticList";
        type Type = super::SyntheticList;
        type Interfaces = (gio::ListModel,);
    }

    impl ObjectImpl for SyntheticList {}

    impl ListModelImpl for SyntheticList {
        fn item_type(&self) -> glib::Type {
            gtk::StringObject::static_type()
        }

        fn n_items(&self) -> u32 {
            self.rows.get()
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            if position >= self.rows.get() {
                return None;
            }
            let mut items = self.items.borrow_mut();
            if let Some(item) = items.get(&position).and_then(glib::WeakRef::upgrade) {
                return Some(item.upcast());
            }
            let misses = self.misses.get() + 1;
            // Keep item identity while GTK retains the item. Bound dead cache entries on scroll.
            if misses == 512 {
                items.retain(|_, item| item.upgrade().is_some());
                self.misses.set(0);
            } else {
                self.misses.set(misses);
            }
            let item = gtk::StringObject::new("");
            items.insert(position, item.downgrade());
            Some(item.upcast())
        }
    }
}

glib::wrapper! {
    pub struct SyntheticList(ObjectSubclass<synthetic_list::SyntheticList>)
        @implements gio::ListModel;
}
